use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

pub const SHELL_BUS_NAME: &str = "io.github.irelandqlan.Pilot.Shell";
pub const SHELL_OBJECT_PATH: &str = "/io/github/irelandqlan/Pilot/Shell";
pub const SHELL_INTERFACE: &str = "io.github.irelandqlan.Pilot.Shell";

/// Lightweight check for whether the optional Pilot GNOME Shell extension
/// currently owns its D-Bus name on the session bus.
pub fn is_extension_available() -> bool {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    let Ok(res) = bus.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&(SHELL_BUS_NAME,).to_variant()),
        Some(glib::VariantTy::new("(b)").unwrap()),
        gio::DBusCallFlags::NONE,
        200,
        gio::Cancellable::NONE,
    ) else {
        return false;
    };
    res.child_value(0).get::<bool>().unwrap_or(false)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellContext {
    pub overview: bool,
    pub quick_settings: bool,
    pub modal: bool,
    pub fullscreen: bool,
    pub wm_class: String,
    pub title: String,
    pub window_type: String,
    pub tv_mode: bool,
}

impl ShellContext {
    /// Parse the flat JSON object emitted by Pilot's GNOME Shell extension.
    pub fn from_json(json: &str) -> Option<Self> {
        let trimmed = json.trim();
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            return None;
        }
        let mut ctx = ShellContext::default();
        ctx.overview = extract_json_bool(trimmed, "overview").unwrap_or(false);
        ctx.quick_settings = extract_json_bool(trimmed, "quick_settings").unwrap_or(false);
        ctx.modal = extract_json_bool(trimmed, "modal").unwrap_or(false);
        ctx.fullscreen = extract_json_bool(trimmed, "fullscreen").unwrap_or(false);
        ctx.tv_mode = extract_json_bool(trimmed, "tv_mode").unwrap_or(false);
        ctx.wm_class = extract_json_string(trimmed, "wm_class").unwrap_or_default();
        ctx.title = extract_json_string(trimmed, "title").unwrap_or_default();
        ctx.window_type = extract_json_string(trimmed, "window_type").unwrap_or_else(|| "normal".to_string());
        Some(ctx)
    }

    /// Returns true when the OK button should act as Spacebar (media playback)
    /// instead of Enter (UI navigation / dialogs / desktop).
    pub fn should_use_space(&self, media_apps: &[String]) -> bool {
        // Shell UI overlays and non-normal windows (dialogs, menus) always want Enter
        if self.overview || self.quick_settings || self.modal {
            return false;
        }
        if !self.window_type.is_empty() && self.window_type != "normal" {
            return false;
        }
        // Any truly fullscreen window (e.g. YouTube fullscreen, movie player) wants Space
        if self.fullscreen {
            return true;
        }
        // Dedicated media player apps (e.g. Showtime, mpv, vlc) want Space even when windowed
        let wm_lower = self.wm_class.to_lowercase();
        if !wm_lower.is_empty() {
            for app in media_apps {
                let a = app.trim().to_lowercase();
                if !a.is_empty() && (wm_lower == a || wm_lower.contains(&a)) {
                    return true;
                }
            }
        }
        false
    }

    /// Returns true if the focused window is a browser or file manager where
    /// Back should send Alt+Left when not fullscreen/modal/overview.
    pub fn is_back_navigable_app(&self, browser_apps: &[String]) -> bool {
        if self.overview || self.quick_settings || self.modal || self.fullscreen {
            return false;
        }
        if !self.window_type.is_empty() && self.window_type != "normal" {
            return false;
        }
        let wm_lower = self.wm_class.to_lowercase();
        if wm_lower.is_empty() {
            return false;
        }
        for app in browser_apps {
            let a = app.trim().to_lowercase();
            if !a.is_empty() && (wm_lower == a || wm_lower.contains(&a)) {
                return true;
            }
        }
        false
    }
}

fn find_json_key_value_start(json: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{}\"", key);
    let mut search_from = 0;
    while let Some(pos) = json[search_from..].find(&needle) {
        let abs_pos = search_from + pos;
        let after_key = abs_pos + needle.len();
        let rest = &json[after_key..];
        let trimmed_rest = rest.trim_start();
        if let Some(after_colon) = trimmed_rest.strip_prefix(':') {
            let offset = rest.len() - after_colon.len();
            let val_start = after_key + offset;
            let ws_len = json[val_start..].len() - json[val_start..].trim_start().len();
            return Some(val_start + ws_len);
        }
        search_from = after_key;
    }
    None
}

fn extract_json_bool(json: &str, key: &str) -> Option<bool> {
    let start = find_json_key_value_start(json, key)?;
    let rest = &json[start..];
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let start = find_json_key_value_start(json, key)?;
    let bytes = json[start..].as_bytes();
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = json[start + 1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => {
                if let Some(esc) = chars.next() {
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        other => out.push(other),
                    }
                }
            }
            other => out.push(other),
        }
    }
    None
}

#[derive(Clone)]
pub struct ShellBridge {
    context: Arc<RwLock<Option<ShellContext>>>,
    connected: Arc<AtomicBool>,
    conn: Arc<Mutex<Option<gio::DBusConnection>>>,
}

impl ShellBridge {
    pub fn start(
        stop_flag: Arc<AtomicBool>,
        active_mode: Arc<Mutex<String>>,
        config_arc: Arc<RwLock<crate::AppConfig>>,
    ) -> Self {
        let context = Arc::new(RwLock::new(None));
        let connected = Arc::new(AtomicBool::new(false));
        let conn_slot: Arc<Mutex<Option<gio::DBusConnection>>> = Arc::new(Mutex::new(None));

        let ctx_c = context.clone();
        let conn_flag_c = connected.clone();
        let conn_slot_c = conn_slot.clone();

        thread::spawn(move || {
            let main_ctx = glib::MainContext::new();
            let main_loop = glib::MainLoop::new(Some(&main_ctx), false);

            main_ctx.with_thread_default(|| {
                let bus = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
                    Ok(b) => b,
                    Err(e) => {
                        eprintln!("[ShellBridge] Could not connect to session D-Bus: {}", e);
                        return;
                    }
                };

                if let Ok(mut lock) = conn_slot_c.lock() {
                    *lock = Some(bus.clone());
                }

                let proxy = match gio::DBusProxy::new_sync(
                    &bus,
                    gio::DBusProxyFlags::NONE,
                    None,
                    Some(SHELL_BUS_NAME),
                    SHELL_OBJECT_PATH,
                    SHELL_INTERFACE,
                    gio::Cancellable::NONE,
                ) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("[ShellBridge] Could not create D-Bus proxy: {}", e);
                        return;
                    }
                };

                let refresh_from_proxy = {
                    let ctx_r = ctx_c.clone();
                    let flag_r = conn_flag_c.clone();
                    move |p: &gio::DBusProxy| {
                        if p.name_owner().is_some() {
                            flag_r.store(true, Ordering::SeqCst);
                            if let Ok(res) = p.call_sync(
                                "GetContext",
                                None,
                                gio::DBusCallFlags::NONE,
                                250,
                                gio::Cancellable::NONE,
                            ) {
                                if let Some(json_str) = res.child_value(0).str() {
                                    if let Some(parsed) = ShellContext::from_json(json_str) {
                                        if let Ok(mut w) = ctx_r.write() {
                                            *w = Some(parsed);
                                        }
                                    }
                                }
                            }
                        } else {
                            flag_r.store(false, Ordering::SeqCst);
                            if let Ok(mut w) = ctx_r.write() {
                                *w = None;
                            }
                        }
                    }
                };

                // Initial fetch
                refresh_from_proxy(&proxy);
                if conn_flag_c.load(Ordering::SeqCst) {
                    eprintln!("[ShellBridge] Connected to GNOME Shell extension ({})", SHELL_BUS_NAME);
                }

                // Track extension enable / disable / shell restart
                let refresh_clone = refresh_from_proxy.clone();
                proxy.connect_notify_local(Some("g-name-owner"), move |p, _| {
                    let has_owner = p.name_owner().is_some();
                    if has_owner {
                        eprintln!("[ShellBridge] GNOME Shell extension appeared on D-Bus");
                    } else {
                        eprintln!("[ShellBridge] GNOME Shell extension disconnected; using fallbacks");
                    }
                    refresh_clone(p);
                });

                // Track live signals from the extension
                let ctx_sig = ctx_c.clone();
                let flag_sig = conn_flag_c.clone();
                let mode_sig = active_mode.clone();
                let cfg_sig = config_arc.clone();
                let bus_sig = bus.clone();

                proxy.connect_g_signal(move |_p, _sender, signal_name, params| {
                    if signal_name == "ContextChanged" {
                        flag_sig.store(true, Ordering::SeqCst);
                        if let Some(json_str) = params.child_value(0).str() {
                            if let Some(parsed) = ShellContext::from_json(json_str) {
                                if let Ok(mut w) = ctx_sig.write() {
                                    *w = Some(parsed);
                                }
                            }
                        }
                    } else if signal_name == "ModeRequested" {
                        if let Some(target_mode) = params.child_value(0).str() {
                            let target = target_mode.to_string();
                            let (available, icon, title, sound_enabled, osd_enabled) = {
                                let cfg = cfg_sig.read().unwrap();
                                (
                                    crate::get_available_modes(&cfg),
                                    crate::get_mode_icon(&cfg, &target),
                                    crate::get_mode_title(&target),
                                    cfg.general.sound_feedback,
                                    cfg.general.osd_feedback,
                                )
                            };
                            if available.contains(&target) {
                                if let Ok(mut cur) = mode_sig.lock() {
                                    *cur = target.clone();
                                }
                                if sound_enabled {
                                    crate::remote::play_sound(&target);
                                }
                                if osd_enabled {
                                    let _ = bus_sig.call_sync(
                                        Some(SHELL_BUS_NAME),
                                        SHELL_OBJECT_PATH,
                                        SHELL_INTERFACE,
                                        "ShowOsd",
                                        Some(&(icon.as_str(), title.as_str()).to_variant()),
                                        None,
                                        gio::DBusCallFlags::NONE,
                                        250,
                                        gio::Cancellable::NONE,
                                    );
                                }
                                let _ = bus_sig.call_sync(
                                    Some(SHELL_BUS_NAME),
                                    SHELL_OBJECT_PATH,
                                    SHELL_INTERFACE,
                                    "SetPilotState",
                                    Some(&(target.as_str(), title.as_str(), true, "idle").to_variant()),
                                    None,
                                    gio::DBusCallFlags::NONE,
                                    250,
                                    gio::Cancellable::NONE,
                                );
                            }
                        }
                    }
                });

                // Poll stop_flag periodically using a source attached strictly to this thread's
                // MainContext (never MainContext::default(), which GTK owns on the main thread).
                let loop_c = main_loop.clone();
                let stop_c = stop_flag.clone();
                let source = glib::timeout_source_new(
                    std::time::Duration::from_millis(500),
                    None,
                    glib::Priority::DEFAULT,
                    move || {
                        if stop_c.load(Ordering::SeqCst) {
                            loop_c.quit();
                            glib::ControlFlow::Break
                        } else {
                            glib::ControlFlow::Continue
                        }
                    },
                );
                source.attach(Some(&main_ctx));

                main_loop.run();
            }).ok();
        });

        Self {
            context,
            connected,
            conn: conn_slot,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    pub fn get_context(&self) -> Option<ShellContext> {
        if !self.is_connected() {
            return None;
        }
        self.context.read().ok().and_then(|g| g.clone())
    }

    fn call_void(&self, method: &str, params: Option<&glib::Variant>) -> bool {
        if !self.is_connected() {
            return false;
        }
        let bus = match self.conn.lock().ok().and_then(|g| g.clone()) {
            Some(b) => b,
            None => return false,
        };
        bus.call_sync(
            Some(SHELL_BUS_NAME),
            SHELL_OBJECT_PATH,
            SHELL_INTERFACE,
            method,
            params,
            None,
            gio::DBusCallFlags::NONE,
            250,
            gio::Cancellable::NONE,
        )
        .is_ok()
    }

    pub fn show_osd(&self, icon_name: &str, label: &str) -> bool {
        let params = (icon_name, label).to_variant();
        self.call_void("ShowOsd", Some(&params))
    }

    pub fn toggle_overview(&self) -> bool {
        self.call_void("ToggleOverview", None)
    }

    pub fn close_overview(&self) -> bool {
        self.call_void("CloseOverview", None)
    }

    pub fn toggle_quick_settings(&self) -> bool {
        self.call_void("ToggleQuickSettings", None)
    }

    pub fn close_quick_settings(&self) -> bool {
        self.call_void("CloseQuickSettings", None)
    }

    pub fn close_focused_window(&self) -> bool {
        self.call_void("CloseFocusedWindow", None)
    }

    pub fn toggle_tv_mode(&self) -> bool {
        self.call_void("ToggleTvMode", None)
    }

    pub fn set_pilot_state(&self, active_mode: &str, mode_title: &str, connected: bool, voice_state: &str) {
        let params = (active_mode, mode_title, connected, voice_state).to_variant();
        let _ = self.call_void("SetPilotState", Some(&params));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_shell_context_json() {
        let raw = r#"{"overview":false,"quick_settings":false,"modal":false,"fullscreen":true,"wm_class":"firefox","title":"Big Buck \"Bunny\" - YouTube","window_type":"normal","tv_mode":true}"#;
        let ctx = ShellContext::from_json(raw).expect("valid json");
        assert!(!ctx.overview);
        assert!(!ctx.quick_settings);
        assert!(!ctx.modal);
        assert!(ctx.fullscreen);
        assert!(ctx.tv_mode);
        assert_eq!(ctx.wm_class, "firefox");
        assert_eq!(ctx.title, "Big Buck \"Bunny\" - YouTube");
        assert_eq!(ctx.window_type, "normal");
    }

    #[test]
    fn test_smart_ok_decisions() {
        let media_apps = vec!["org.gnome.Showtime".into(), "mpv".into()];

        // Fullscreen YouTube -> Space (consistent when paused or playing)
        let yt_fs = ShellContext {
            fullscreen: true,
            wm_class: "firefox".into(),
            window_type: "normal".into(),
            ..Default::default()
        };
        assert!(yt_fs.should_use_space(&media_apps));

        // Windowed Firefox browsing -> Enter
        let yt_win = ShellContext {
            fullscreen: false,
            wm_class: "firefox".into(),
            window_type: "normal".into(),
            ..Default::default()
        };
        assert!(!yt_win.should_use_space(&media_apps));

        // Windowed Showtime -> Space
        let showtime = ShellContext {
            fullscreen: false,
            wm_class: "org.gnome.Showtime".into(),
            window_type: "normal".into(),
            ..Default::default()
        };
        assert!(showtime.should_use_space(&media_apps));

        // Overview open over fullscreen video -> Enter
        let overview_over_video = ShellContext {
            overview: true,
            fullscreen: true,
            wm_class: "firefox".into(),
            window_type: "normal".into(),
            ..Default::default()
        };
        assert!(!overview_over_video.should_use_space(&media_apps));

        // Dialog over Showtime -> Enter
        let dialog_over_showtime = ShellContext {
            wm_class: "org.gnome.Showtime".into(),
            window_type: "dialog".into(),
            ..Default::default()
        };
        assert!(!dialog_over_showtime.should_use_space(&media_apps));
    }

    #[test]
    fn test_smart_back_navigable() {
        let browsers = vec!["firefox".into(), "org.gnome.Nautilus".into()];

        let firefox_win = ShellContext {
            wm_class: "firefox".into(),
            window_type: "normal".into(),
            ..Default::default()
        };
        assert!(firefox_win.is_back_navigable_app(&browsers));

        let firefox_fs = ShellContext {
            fullscreen: true,
            wm_class: "firefox".into(),
            window_type: "normal".into(),
            ..Default::default()
        };
        assert!(!firefox_fs.is_back_navigable_app(&browsers));
    }

    #[test]
    fn test_shell_bridge_no_main_context_panic() {
        let default_ctx = glib::MainContext::default();
        let _guard = default_ctx.acquire().expect("acquire default context on test thread");

        let stop = Arc::new(AtomicBool::new(false));
        let mode = Arc::new(Mutex::new("media".to_string()));
        let cfg = Arc::new(RwLock::new(crate::AppConfig {
            device: crate::DeviceConfig {
                enabled: true,
                name_pattern: "Chromecast Remote".into(),
                grab_device: true,
                reconnect_poll_interval: 1.0,
            },
            general: crate::GeneralConfig {
                initial_mode: "media".into(),
                long_press_threshold_sec: 0.4,
                notifications: true,
                sound_feedback: false,
                hide_on_close: true,
                osd_feedback: true,
                media_apps: crate::default_media_apps(),
                browser_apps: crate::default_browser_apps(),
            },
            mouse: crate::MouseConfig {
                base_speed: 12.0,
                max_speed: 75.0,
                acceleration: 1.25,
                poll_rate_ms: 16,
                scroll_step: 2,
            },
            voice: crate::VoiceConfig {
                enabled: false,
                model: "base".into(),
                min_duration_sec: 0.35,
                auto_spacing: true,
                device: "cpu".into(),
                compute_type: "int8".into(),
            },
            mode: toml::Table::new(),
        }));

        let _bridge = ShellBridge::start(stop.clone(), mode, cfg);
        std::thread::sleep(std::time::Duration::from_millis(120));
        stop.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
