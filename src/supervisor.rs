use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyPlan {
    pub start_remote: bool,
    pub stop_remote: bool,
    pub restart_remote: bool,
    pub start_voice_stack: bool,
    pub stop_voice_stack: bool,
    pub restart_voice_only: bool,
    pub whisper_model_reloading: bool,
}

impl ApplyPlan {
    pub fn needs_worker_action(&self) -> bool {
        self.start_remote
            || self.stop_remote
            || self.restart_remote
            || self.start_voice_stack
            || self.stop_voice_stack
            || self.restart_voice_only
    }
}

pub fn compute_apply_plan(old: &crate::AppConfig, new: &crate::AppConfig) -> ApplyPlan {
    let mut plan = ApplyPlan::default();

    // Remote controller engine: mouse.*, mode.*, general.*, reconnect_poll_interval
    // all hot-reload in 0ms through Arc<RwLock<AppConfig>>.
    match (old.device.enabled, new.device.enabled) {
        (false, true) => plan.start_remote = true,
        (true, false) => plan.stop_remote = true,
        (true, true) => {
            if old.device.name_pattern != new.device.name_pattern
                || old.device.grab_device != new.device.grab_device
            {
                plan.restart_remote = true;
            }
        }
        (false, false) => {}
    }

    // Voice engine & BLE mic: only toggle atvvoice when voice.enabled changes;
    // model/device/precision/threshold edits restart voice_daemon.py alone.
    match (old.voice.enabled, new.voice.enabled) {
        (false, true) => plan.start_voice_stack = true,
        (true, false) => plan.stop_voice_stack = true,
        (true, true) => {
            if old.voice != new.voice {
                plan.restart_voice_only = true;
                plan.whisper_model_reloading = old.voice.model != new.voice.model
                    || old.voice.device != new.voice.device
                    || old.voice.compute_type != new.voice.compute_type;
            }
        }
        (false, false) => {}
    }

    plan
}

#[derive(Clone)]
pub struct WorkerSupervisor {
    started: Arc<AtomicBool>,
    remote_stop: Arc<AtomicBool>,
    remote_running: Arc<AtomicBool>,
    remote_config: Arc<RwLock<crate::AppConfig>>,
    remote_child: Arc<Mutex<Option<Child>>>,
    voice_child: Arc<Mutex<Option<Child>>>,
    atv_child: Arc<Mutex<Option<Child>>>,
    worker_op_lock: Arc<Mutex<()>>,
}

impl Default for WorkerSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkerSupervisor {
    pub fn new() -> Self {
        let default_cfg = crate::AppConfig {
            device: crate::DeviceConfig {
                enabled: true,
                name_pattern: "Chromecast Remote".into(),
                grab_device: true,
                reconnect_poll_interval: 1.0,
            },
            general: crate::GeneralConfig {
                initial_mode: "media".into(),
                long_press_threshold_sec: 0.5,
                notifications: true,
                sound_feedback: false,
                hide_on_close: true,
                osd_feedback: true,
                media_apps: crate::default_media_apps(),
                browser_apps: crate::default_browser_apps(),
            },
            mouse: crate::MouseConfig {
                base_speed: 10.0,
                max_speed: 100.0,
                acceleration: 1.5,
                poll_rate_ms: 10,
                scroll_step: 1,
            },
            voice: crate::VoiceConfig {
                enabled: true,
                model: "base".into(),
                min_duration_sec: 0.5,
                auto_spacing: true,
                device: "cpu".into(),
                compute_type: "float32".into(),
            },
            mode: toml::Table::new(),
        };

        let initial_cfg = crate::load_config().unwrap_or(default_cfg);

        Self {
            started: Arc::new(AtomicBool::new(false)),
            remote_stop: Arc::new(AtomicBool::new(false)),
            remote_running: Arc::new(AtomicBool::new(false)),
            remote_config: Arc::new(RwLock::new(initial_cfg)),
            remote_child: Arc::new(Mutex::new(None)),
            voice_child: Arc::new(Mutex::new(None)),
            atv_child: Arc::new(Mutex::new(None)),
            worker_op_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn update_config(&self, cfg: crate::AppConfig) {
        if let Ok(mut lock) = self.remote_config.write() {
            *lock = cfg;
        }
    }

    pub fn find_python() -> PathBuf {
        let home = glib_home_dir();
        let is_system_install = std::env::current_exe()
            .ok()
            .map(|p| p.starts_with("/usr") || p.starts_with("/app"))
            .unwrap_or(false);

        let mut candidates = Vec::new();
        if !is_system_install {
            candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/venv/bin/python3")));
            candidates.push(home.join(".local/share/pilot/venv/bin/python3"));
            candidates.push(home.join(".local/share/chromecast-remote/venv/bin/python3"));
            candidates.push(PathBuf::from("/app/bin/python3"));
            candidates.push(PathBuf::from("/usr/bin/python3"));
        } else {
            candidates.push(home.join(".local/share/pilot/venv/bin/python3"));
            candidates.push(home.join(".local/share/chromecast-remote/venv/bin/python3"));
            candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/venv/bin/python3")));
            candidates.push(PathBuf::from("/app/bin/python3"));
            candidates.push(PathBuf::from("/usr/bin/python3"));
        }

        for p in candidates {
            if p.exists() {
                return p;
            }
        }
        PathBuf::from("python3")
    }

    pub fn find_script(script_name: &str) -> Option<PathBuf> {
        let home = glib_home_dir();
        let is_system_install = std::env::current_exe()
            .ok()
            .map(|p| p.starts_with("/usr") || p.starts_with("/app"))
            .unwrap_or(false);

        let mut candidates = Vec::new();
        if !is_system_install {
            candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"))).join(script_name));
            if let Ok(cur_exe) = std::env::current_exe() {
                if let Some(p) = cur_exe.parent() {
                    candidates.push(p.join(script_name));
                    if let Some(pp) = p.parent() {
                        if let Some(ppp) = pp.parent() {
                            candidates.push(ppp.join(script_name));
                        }
                    }
                }
            }
            candidates.push(home.join(".local/share/pilot").join(script_name));
            candidates.push(PathBuf::from("/app/libexec/pilot").join(script_name));
            candidates.push(PathBuf::from("/usr/libexec/pilot").join(script_name));
        } else {
            candidates.push(home.join(".local/share/pilot").join(script_name));
            candidates.push(PathBuf::from("/app/libexec/pilot").join(script_name));
            candidates.push(PathBuf::from("/usr/libexec/pilot").join(script_name));
            candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"))).join(script_name));
        }
        candidates.push(home.join(".local/share/chromecast-remote").join(script_name));

        for p in candidates {
            if p.exists() {
                return Some(p);
            }
        }
        None
    }

    pub fn find_atvvoice() -> Option<PathBuf> {
        let home = glib_home_dir();
        let is_system_install = std::env::current_exe()
            .ok()
            .map(|p| p.starts_with("/usr") || p.starts_with("/app"))
            .unwrap_or(false);

        let mut candidates = Vec::new();
        if !is_system_install {
            candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/bin/atvvoice")));
            candidates.push(PathBuf::from("/app/bin/atvvoice"));
            candidates.push(PathBuf::from("/app/libexec/pilot/atvvoice"));
            candidates.push(PathBuf::from("/usr/libexec/pilot/atvvoice"));
            candidates.push(home.join(".local/bin/atvvoice"));
        } else {
            candidates.push(PathBuf::from("/app/bin/atvvoice"));
            candidates.push(PathBuf::from("/app/libexec/pilot/atvvoice"));
            candidates.push(PathBuf::from("/usr/libexec/pilot/atvvoice"));
            candidates.push(home.join(".local/bin/atvvoice"));
            candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/bin/atvvoice")));
        }
        candidates.push(home.join(".local/share/chromecast-remote/bin/atvvoice"));

        for p in candidates {
            if p.exists() {
                return Some(p);
            }
        }
        None
    }

    // --- Remote Controller Worker ---

    pub fn is_remote_running(&self) -> bool {
        if self.remote_running.load(Ordering::SeqCst) {
            return true;
        }
        let mut lock = self.remote_child.lock().unwrap();
        if check_child_running(&mut lock) {
            return true;
        }
        is_systemd_unit_active("pilot-remote.service")
            || is_systemd_unit_active("chromecast-remote.service")
    }

    pub fn start_remote(&self) -> bool {
        if self.remote_running.load(Ordering::SeqCst) {
            return true;
        }

        // Stop legacy systemd unit if active to avoid EVIOCGRAB conflict
        stop_systemd_unit_if_active(&["pilot-remote.service", "chromecast-remote.service"]);

        if let Ok(c) = crate::load_config() {
            self.update_config(c);
        }

        self.remote_stop.store(false, Ordering::SeqCst);
        self.remote_running.store(true, Ordering::SeqCst);

        let stop_flag = self.remote_stop.clone();
        let running_flag = self.remote_running.clone();
        let config_arc = self.remote_config.clone();

        eprintln!("[Supervisor] Starting native Rust remote engine thread...");
        std::thread::spawn(move || {
            if let Err(e) = crate::remote::run_remote_controller(stop_flag, config_arc) {
                eprintln!("[Supervisor] Remote controller error: {}", e);
            }
            running_flag.store(false, Ordering::SeqCst);
        });

        true
    }

    pub fn stop_remote(&self) {
        self.remote_stop.store(true, Ordering::SeqCst);
        self.remote_running.store(false, Ordering::SeqCst);

        let mut lock = self.remote_child.lock().unwrap();
        stop_child(&mut lock);
        stop_systemd_unit_if_active(&["pilot-remote.service", "chromecast-remote.service"]);
    }

    // --- Voice Dictation Worker ---

    pub fn is_voice_running(&self) -> bool {
        let mut lock = self.voice_child.lock().unwrap();
        if check_child_running(&mut lock) {
            return true;
        }
        is_systemd_unit_active("pilot-voice.service")
            || is_systemd_unit_active("chromecast-voice.service")
    }

    pub fn start_voice(&self) -> bool {
        let mut lock = self.voice_child.lock().unwrap();
        if check_child_running(&mut lock) {
            return true;
        }

        // Kill any orphaned voice_daemon processes to prevent VRAM memory leak
        let _ = Command::new("pkill")
            .args(["-f", "voice_daemon.py"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        stop_systemd_unit_if_active(&["pilot-voice.service", "chromecast-voice.service"]);

        let python = Self::find_python();
        let script = match Self::find_script("voice_daemon.py") {
            Some(s) => s,
            None => {
                eprintln!("[Supervisor] voice_daemon.py not found");
                return false;
            }
        };

        eprintln!("[Supervisor] Spawning voice daemon: {:?} {:?}", python, script);
        let mut cmd = Command::new(&python);
        cmd.arg(&script).env("PYTHONUNBUFFERED", "1");
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        match cmd.spawn() {
            Ok(child) => {
                *lock = Some(child);
                true
            }
            Err(e) => {
                eprintln!("[Supervisor] Failed to spawn voice daemon: {}", e);
                false
            }
        }
    }

    pub fn stop_voice(&self) {
        let mut lock = self.voice_child.lock().unwrap();
        stop_child(&mut lock);
        stop_systemd_unit_if_active(&["pilot-voice.service", "chromecast-voice.service"]);
    }

    // --- ATVVoice BLE Audio Worker ---

    pub fn is_atv_running(&self) -> bool {
        let mut lock = self.atv_child.lock().unwrap();
        if check_child_running(&mut lock) {
            return true;
        }
        is_systemd_unit_active("atvvoice.service")
    }

    pub fn start_atv(&self) -> bool {
        let mut lock = self.atv_child.lock().unwrap();
        if check_child_running(&mut lock) {
            return true;
        }

        // Kill any orphaned atvvoice processes
        let _ = Command::new("pkill")
            .args(["-x", "atvvoice"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        stop_systemd_unit_if_active(&["atvvoice.service"]);

        let bin = match Self::find_atvvoice() {
            Some(b) => b,
            None => {
                eprintln!("[Supervisor] atvvoice binary not found");
                return false;
            }
        };

        let mac_opt = crate::remote::discover_chromecast_mac();
        let mut cmd = Command::new(&bin);
        if let Some(ref mac) = mac_opt {
            eprintln!("[Supervisor] Discovered Chromecast remote MAC: {}", mac);
            cmd.args(["-d", mac, "--frame-timeout", "0", "-g", "10"]);
        } else {
            cmd.args(["--frame-timeout", "0", "-g", "10"]);
        }

        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }

        eprintln!("[Supervisor] Spawning atvvoice: {:?}", bin);
        match cmd.spawn() {
            Ok(child) => {
                *lock = Some(child);
                true
            }
            Err(e) => {
                eprintln!("[Supervisor] Failed to spawn atvvoice: {}", e);
                false
            }
        }
    }

    pub fn stop_atv(&self) {
        let mut lock = self.atv_child.lock().unwrap();
        stop_child(&mut lock);
        stop_systemd_unit_if_active(&["atvvoice.service"]);
    }

    // --- Global Controls ---

    pub fn start_all(&self, remote_enabled: bool, voice_enabled: bool) {
        self.started.store(true, Ordering::SeqCst);
        if remote_enabled {
            self.start_remote();
        }
        if voice_enabled {
            self.start_voice();
            self.start_atv();
        }
    }

    pub fn stop_all(&self) {
        if !self.started.swap(false, Ordering::SeqCst) {
            return;
        }
        eprintln!("[Supervisor] Shutting down all Pilot workers...");
        self.stop_remote();
        self.stop_voice();
        self.stop_atv();
    }

    pub fn restart_all(&self, remote_enabled: bool, voice_enabled: bool) {
        let sup = self.clone();
        std::thread::spawn(move || {
            let _guard = sup.worker_op_lock.lock().unwrap_or_else(|e| e.into_inner());
            sup.stop_all();
            std::thread::sleep(Duration::from_millis(200));
            sup.start_all(remote_enabled, voice_enabled);
        });
    }

    /// Hot-reloads the in-memory config immediately (0ms) and performs only the
    /// minimal targeted worker transitions required by the diff on a background thread.
    pub fn apply_config_diff(&self, old: &crate::AppConfig, new: &crate::AppConfig) -> ApplyPlan {
        self.update_config(new.clone());
        let plan = compute_apply_plan(old, new);
        if !plan.needs_worker_action() {
            return plan;
        }

        let sup = self.clone();
        let plan_bg = plan.clone();
        std::thread::spawn(move || {
            let _guard = sup.worker_op_lock.lock().unwrap_or_else(|e| e.into_inner());
            if plan_bg.stop_remote {
                sup.stop_remote();
            } else if plan_bg.restart_remote {
                sup.stop_remote();
                std::thread::sleep(Duration::from_millis(150));
                sup.start_remote();
            } else if plan_bg.start_remote {
                sup.start_remote();
            }

            if plan_bg.stop_voice_stack {
                sup.stop_voice();
                sup.stop_atv();
            } else if plan_bg.start_voice_stack {
                sup.start_voice();
                sup.start_atv();
            } else if plan_bg.restart_voice_only {
                sup.stop_voice();
                std::thread::sleep(Duration::from_millis(150));
                sup.start_voice();
            }
        });

        plan
    }
}

// Note: WorkerSupervisor is Clone and shared across UI signal handlers;
// shutdown is handled explicitly by app.connect_shutdown, SIGTERM, and SIGINT.

// --- Internal Helpers ---

fn glib_home_dir() -> PathBuf {
    gtk::glib::home_dir()
}

fn check_child_running(child_opt: &mut Option<Child>) -> bool {
    if let Some(ref mut child) = child_opt {
        match child.try_wait() {
            Ok(Some(_status)) => {
                *child_opt = None;
                false
            }
            Ok(None) => true,
            Err(_) => {
                *child_opt = None;
                false
            }
        }
    } else {
        false
    }
}

fn stop_child(child_opt: &mut Option<Child>) {
    if let Some(mut child) = child_opt.take() {
        let pid = child.id();
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
        std::thread::sleep(Duration::from_millis(120));
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}

fn is_systemd_unit_active(unit_name: &str) -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", unit_name])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn stop_systemd_unit_if_active(units: &[&str]) {
    for unit in units {
        if is_systemd_unit_active(unit) {
            let _ = Command::new("systemctl")
                .args(["--user", "stop", unit])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_cfg() -> crate::AppConfig {
        crate::AppConfig {
            device: crate::DeviceConfig {
                enabled: true,
                name_pattern: "Chromecast Remote".into(),
                grab_device: true,
                reconnect_poll_interval: 1.5,
            },
            general: crate::GeneralConfig {
                initial_mode: "media".into(),
                long_press_threshold_sec: 0.4,
                notifications: false,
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
                enabled: true,
                model: "medium.en".into(),
                min_duration_sec: 0.35,
                auto_spacing: true,
                device: "cuda".into(),
                compute_type: "float16".into(),
            },
            mode: toml::Table::new(),
        }
    }

    #[test]
    fn test_hot_reload_settings_require_no_restart() {
        let old = base_cfg();
        let mut new = old.clone();
        new.mouse.base_speed = 20.0;
        new.general.osd_feedback = false;
        new.general.long_press_threshold_sec = 0.6;
        new.device.reconnect_poll_interval = 3.0;
        crate::set_button_actions(&mut new, "media", "KEY_SELECT", Some("key:KEY_ENTER".into()), None, None);

        let plan = compute_apply_plan(&old, &new);
        assert!(!plan.needs_worker_action());
    }

    #[test]
    fn test_device_filter_restarts_remote_only() {
        let old = base_cfg();
        let mut new = old.clone();
        new.device.grab_device = false;

        let plan = compute_apply_plan(&old, &new);
        assert!(plan.restart_remote);
        assert!(!plan.restart_voice_only);
        assert!(!plan.start_voice_stack);
        assert!(!plan.stop_voice_stack);
    }

    #[test]
    fn test_voice_model_change_restarts_voice_only() {
        let old = base_cfg();
        let mut new = old.clone();
        new.voice.model = "small.en".into();

        let plan = compute_apply_plan(&old, &new);
        assert!(plan.restart_voice_only);
        assert!(plan.whisper_model_reloading);
        assert!(!plan.restart_remote);
        assert!(!plan.start_voice_stack);
        assert!(!plan.stop_voice_stack);
    }

    #[test]
    fn test_voice_disable_stops_voice_stack_only() {
        let old = base_cfg();
        let mut new = old.clone();
        new.voice.enabled = false;

        let plan = compute_apply_plan(&old, &new);
        assert!(plan.stop_voice_stack);
        assert!(!plan.stop_remote);
        assert!(!plan.restart_remote);
    }
}
