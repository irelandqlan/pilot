#![allow(deprecated)]

use adw::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::rc::Rc;

pub mod config;
pub mod mouse;
pub mod remote;
pub mod shell_bridge;
mod supervisor;
pub mod system_actions;
mod ui;

pub use config::*;
pub use system_actions::{request_portal_background, set_portal_background_status};
use supervisor::WorkerSupervisor;

fn main() {
    let resources = gtk::gio::Resource::from_data(&gtk::glib::Bytes::from_static(include_bytes!(
        concat!(env!("CARGO_MANIFEST_DIR"), "/data/resources.gresource")
    )))
    .expect("Failed to load GResource bundle");
    gtk::gio::resources_register(&resources);

    let supervisor = WorkerSupervisor::new();

    let app = adw::Application::builder()
        .application_id("io.github.irelandqlan.Pilot")
        .build();

    let hold_guard: Rc<RefCell<Option<gtk::gio::ApplicationHoldGuard>>> =
        Rc::new(RefCell::new(None));

    let supervisor_shutdown = supervisor.clone();
    let hold_shutdown = hold_guard.clone();
    app.connect_shutdown(move |_| {
        *hold_shutdown.borrow_mut() = None;
        supervisor_shutdown.stop_all();
    });

    // Handle SIGTERM (e.g. GNOME Shell Quick Settings Background Apps 'X')
    let supervisor_sigterm = supervisor.clone();
    let app_sigterm = app.clone();
    let hold_sigterm = hold_guard.clone();
    glib::unix_signal_add_local(libc::SIGTERM, move || {
        eprintln!(
            "[Pilot] Caught SIGTERM (GNOME Background Apps X clicked). Shutting down all workers..."
        );
        *hold_sigterm.borrow_mut() = None;
        supervisor_sigterm.stop_all();
        app_sigterm.quit();
        glib::ControlFlow::Break
    });

    // Handle SIGINT (Ctrl+C in terminal)
    let supervisor_sigint = supervisor.clone();
    let app_sigint = app.clone();
    let hold_sigint = hold_guard.clone();
    glib::unix_signal_add_local(libc::SIGINT, move || {
        eprintln!("[Pilot] Caught SIGINT. Shutting down all workers...");
        *hold_sigint.borrow_mut() = None;
        supervisor_sigint.stop_all();
        app_sigint.quit();
        glib::ControlFlow::Break
    });

    // Start workers and acquire hold guard ONLY in the primary instance (connect_startup)
    // so secondary launches forward Activate to the running instance and exit cleanly.
    let supervisor_startup = supervisor.clone();
    let hold_startup = hold_guard.clone();
    app.connect_startup(move |app| {
        *hold_startup.borrow_mut() = Some(app.hold());
        if let Ok(cfg) = load_config() {
            supervisor_startup.start_all(cfg.device.enabled, cfg.voice.enabled);
        }
        if let Some(display) = gtk::gdk::Display::default() {
            let theme = gtk::IconTheme::for_display(&display);
            theme.add_resource_path("/io/github/irelandqlan/Pilot/icons");
            theme.add_search_path("/app/share/icons/hicolor/scalable/actions");
            theme.add_search_path("/app/share/pilot/icons");
            theme.add_search_path("/usr/share/icons/hicolor/scalable/actions");
            theme.add_search_path("/usr/share/pilot/icons");
            let home = gtk::glib::home_dir();
            theme.add_search_path(home.join(".local/share/chromecast-remote/icons"));
            theme.add_search_path(home.join(".local/share/icons/hicolor/scalable/actions"));
        }
        ui::load_custom_css();
        request_portal_background();
        set_portal_background_status("Searching for remote...");
    });

    let supervisor_ui = supervisor.clone();
    app.connect_activate(move |app| {
        for win in app.windows() {
            win.set_visible(true);
            win.present();
            return;
        }
        ui::build_ui(app, &supervisor_ui);
    });

    app.run();
}
