use evdev::uinput::VirtualDevice;
use evdev::{EventType, InputEvent, Key, RelativeAxisType};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseDirection {
    Up,
    Down,
    Left,
    Right,
}

pub fn parse_mouse_dir(a: &str) -> Option<MouseDirection> {
    match a {
        "mouse:move_up" | "action:mouse_move_up" => Some(MouseDirection::Up),
        "mouse:move_down" | "action:mouse_move_down" => Some(MouseDirection::Down),
        "mouse:move_left" | "action:mouse_move_left" => Some(MouseDirection::Left),
        "mouse:move_right" | "action:mouse_move_right" => Some(MouseDirection::Right),
        _ => None,
    }
}

pub struct MouseEngine {
    uinput: Arc<Mutex<VirtualDevice>>,
    config_arc: Arc<RwLock<crate::AppConfig>>,
    active_directions: Arc<Mutex<HashSet<MouseDirection>>>,
    press_start: Arc<Mutex<Option<Instant>>>,
    running: Arc<AtomicBool>,
    scrolling: Arc<AtomicBool>,
    scroll_delta: Arc<Mutex<i32>>,
}

impl MouseEngine {
    pub fn new(
        uinput: Arc<Mutex<VirtualDevice>>,
        config_arc: Arc<RwLock<crate::AppConfig>>,
    ) -> Self {
        Self {
            uinput,
            config_arc,
            active_directions: Arc::new(Mutex::new(HashSet::new())),
            press_start: Arc::new(Mutex::new(None)),
            running: Arc::new(AtomicBool::new(false)),
            scrolling: Arc::new(AtomicBool::new(false)),
            scroll_delta: Arc::new(Mutex::new(0)),
        }
    }

    pub fn start_motion(&self, dir: MouseDirection) {
        let mut dirs = self.active_directions.lock().unwrap();
        if dirs.is_empty() {
            let mut start = self.press_start.lock().unwrap();
            *start = Some(Instant::now());
        }
        dirs.insert(dir);

        if !self.running.load(Ordering::SeqCst) {
            self.running.store(true, Ordering::SeqCst);

            let uinput_c = self.uinput.clone();
            let dirs_c = self.active_directions.clone();
            let start_c = self.press_start.clone();
            let running_c = self.running.clone();
            let cfg_c = self.config_arc.clone();

            std::thread::spawn(move || {
                while running_c.load(Ordering::SeqCst) {
                    let tick_start = Instant::now();
                    let (base_speed, max_speed, accel_rate, poll_rate) = {
                        let cfg = cfg_c.read().unwrap();
                        (
                            cfg.mouse.base_speed,
                            cfg.mouse.max_speed,
                            cfg.mouse.acceleration,
                            Duration::from_millis(cfg.mouse.poll_rate_ms.max(5)),
                        )
                    };

                    let (dx, dy) = {
                        let active = dirs_c.lock().unwrap();
                        if active.is_empty() {
                            running_c.store(false, Ordering::SeqCst);
                            break;
                        }
                        let elapsed = start_c
                            .lock()
                            .unwrap()
                            .map(|s| s.elapsed().as_secs_f64())
                            .unwrap_or(0.0);

                        let speed = (base_speed * accel_rate.powf(elapsed * 7.0)).min(max_speed);
                        let mut x = 0.0;
                        let mut y = 0.0;
                        if active.contains(&MouseDirection::Left) {
                            x -= speed;
                        }
                        if active.contains(&MouseDirection::Right) {
                            x += speed;
                        }
                        if active.contains(&MouseDirection::Up) {
                            y -= speed;
                        }
                        if active.contains(&MouseDirection::Down) {
                            y += speed;
                        }
                        (x as i32, y as i32)
                    };

                    if dx != 0 || dy != 0 {
                        let mut events = Vec::with_capacity(2);
                        if dx != 0 {
                            events.push(InputEvent::new(
                                EventType::RELATIVE,
                                RelativeAxisType::REL_X.0,
                                dx,
                            ));
                        }
                        if dy != 0 {
                            events.push(InputEvent::new(
                                EventType::RELATIVE,
                                RelativeAxisType::REL_Y.0,
                                dy,
                            ));
                        }
                        if let Ok(mut u) = uinput_c.lock() {
                            let _ = u.emit(&events);
                        }
                    }

                    let spent = tick_start.elapsed();
                    if spent < poll_rate {
                        std::thread::sleep(poll_rate - spent);
                    }
                }
            });
        }
    }

    pub fn stop_motion(&self, dir: MouseDirection) {
        let mut dirs = self.active_directions.lock().unwrap();
        dirs.remove(&dir);
        if dirs.is_empty() {
            self.running.store(false, Ordering::SeqCst);
            let mut start = self.press_start.lock().unwrap();
            *start = None;
        }
    }

    pub fn stop_all(&self) {
        let mut dirs = self.active_directions.lock().unwrap();
        dirs.clear();
        self.running.store(false, Ordering::SeqCst);
        let mut start = self.press_start.lock().unwrap();
        *start = None;
        self.stop_scroll();
    }

    pub fn click(&self, btn: Key) {
        if let Ok(mut u) = self.uinput.lock() {
            let _ = u.emit(&[InputEvent::new(EventType::KEY, btn.code(), 1)]);
        }
        std::thread::sleep(Duration::from_millis(45));
        if let Ok(mut u) = self.uinput.lock() {
            let _ = u.emit(&[InputEvent::new(EventType::KEY, btn.code(), 0)]);
        }
    }

    pub fn drag_toggle(&self) {
        static DRAGGING: AtomicBool = AtomicBool::new(false);
        let was_dragging = DRAGGING.load(Ordering::SeqCst);
        let now_dragging = !was_dragging;
        DRAGGING.store(now_dragging, Ordering::SeqCst);
        let val = if now_dragging { 1 } else { 0 };
        if let Ok(mut u) = self.uinput.lock() {
            let _ = u.emit(&[InputEvent::new(EventType::KEY, Key::BTN_LEFT.code(), val)]);
        }
    }

    pub fn scroll(&self, delta: i32) {
        if let Ok(mut u) = self.uinput.lock() {
            let _ = u.emit(&[InputEvent::new(
                EventType::RELATIVE,
                RelativeAxisType::REL_WHEEL.0,
                delta,
            )]);
        }
    }

    pub fn start_scroll(&self, delta: i32) {
        if let Ok(mut d) = self.scroll_delta.lock() {
            *d = delta;
        }
        if !self.scrolling.load(Ordering::SeqCst) {
            self.scrolling.store(true, Ordering::SeqCst);
            let uinput_c = self.uinput.clone();
            let scrolling_c = self.scrolling.clone();
            let delta_c = self.scroll_delta.clone();

            std::thread::spawn(move || {
                while scrolling_c.load(Ordering::SeqCst) {
                    let d = {
                        let lock = delta_c.lock().unwrap();
                        *lock
                    };
                    if d != 0 {
                        if let Ok(mut u) = uinput_c.lock() {
                            let _ = u.emit(&[InputEvent::new(
                                EventType::RELATIVE,
                                RelativeAxisType::REL_WHEEL.0,
                                d,
                            )]);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            });
        }
    }

    pub fn stop_scroll(&self) {
        self.scrolling.store(false, Ordering::SeqCst);
        if let Ok(mut d) = self.scroll_delta.lock() {
            *d = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mouse_dir() {
        assert_eq!(parse_mouse_dir("mouse:move_up"), Some(MouseDirection::Up));
        assert_eq!(parse_mouse_dir("action:mouse_move_down"), Some(MouseDirection::Down));
        assert_eq!(parse_mouse_dir("mouse:move_left"), Some(MouseDirection::Left));
        assert_eq!(parse_mouse_dir("mouse:move_right"), Some(MouseDirection::Right));
        assert_eq!(parse_mouse_dir("key:KEY_UP"), None);
    }
}
