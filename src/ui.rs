use adw::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::os::unix::net::UnixDatagram;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use crate::config::*;
use crate::supervisor::WorkerSupervisor;

fn setup_reset_button(
    spin_row: &adw::SpinRow,
    default_val: f64,
    tooltip: &str,
    on_change: Rc<dyn Fn()>,
) -> gtk::Button {
    let btn = gtk::Button::builder()
        .icon_name("edit-undo-symbolic")
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .tooltip_text(tooltip)
        .build();

    let update_visibility = {
        let btn = btn.clone();
        let spin_row = spin_row.clone();
        Rc::new(move || {
            let is_diff = (spin_row.value() - default_val).abs() > 0.001;
            btn.set_visible(is_diff);
            btn.set_sensitive(is_diff);
        })
    };

    update_visibility();

    let uv = update_visibility.clone();
    let oc = on_change.clone();
    spin_row.connect_value_notify(move |_| {
        uv();
        oc();
    });

    let sr = spin_row.clone();
    btn.connect_clicked(move |_| {
        sr.set_value(default_val);
    });

    spin_row.add_suffix(&btn);
    btn
}

pub fn load_custom_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(
        "
        .remote-card {
            background: @card_bg_color;
            border-radius: 16px;
            padding: 24px 28px;
        }
        .remote-body {
            background: alpha(@window_fg_color, 0.04);
            border: 1px solid alpha(@window_fg_color, 0.08);
            border-radius: 60px;
            padding: 10px 8px 60px 8px;
        }
        .remote-dpad-dish {
            background: alpha(@window_fg_color, 0.05);
            border-radius: 50%;
            padding: 2px;
        }
        .remote-btn-dpad {
            border-radius: 50%;
            min-width: 30px;
            min-height: 30px;
            padding: 0;
            transition: all 120ms ease-out;
        }
        .remote-btn-center {
            border-radius: 50%;
            min-width: 42px;
            min-height: 42px;
            padding: 0;
            background: alpha(@window_fg_color, 0.07);
            transition: all 120ms ease-out;
        }
        .remote-btn-center:hover {
            background: alpha(@window_fg_color, 0.12);
        }
        .remote-btn-circle {
            border-radius: 50%;
            min-width: 34px;
            min-height: 34px;
            padding: 0;
            transition: all 120ms ease-out;
        }
        .remote-btn-circle-small {
            border-radius: 50%;
            min-width: 26px;
            min-height: 26px;
            padding: 0;
            transition: all 120ms ease-out;
        }
        .remote-btn-assistant {
            background-color: #f7a399;
            color: #202020;
        }
        .remote-btn-assistant:hover {
            background-color: #f8b5ad;
        }
        .remote-bottom-tray {
            background: alpha(@window_fg_color, 0.035);
            border-radius: 18px;
            padding: 3px 6px;
        }
        .remote-mic-dash {
            min-width: 10px;
            min-height: 2px;
            background: alpha(@window_fg_color, 0.25);
            border-radius: 2px;
        }
        .remote-vol-rocker {
            border-radius: 12px;
            background: alpha(@window_fg_color, 0.04);
            padding: 2px;
        }
        .remote-vol-btn {
            min-width: 22px;
            min-height: 32px;
            padding: 0;
            border-radius: 10px;
        }
        .remote-btn-pressed {
            background-color: @accent_bg_color;
            color: @accent_fg_color;
            box-shadow: 0 0 12px @accent_bg_color;
            transform: scale(0.93);
        }
        ",
    );
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

pub fn build_ui(app: &adw::Application, supervisor: &WorkerSupervisor) {
    for win in app.windows() {
        win.set_visible(true);
        win.present();
        return;
    }

    let config_data = match load_config() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("Error loading config: {}", e);
            return;
        }
    };

    let saved_config = Rc::new(RefCell::new(config_data.clone()));
    let config = Rc::new(RefCell::new(config_data));

    // Main Window
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Pilot")
        .default_width(860)
        .default_height(720)
        .width_request(365)
        .build();

    let toast_overlay = adw::ToastOverlay::new();

    // ==========================================
    // NAVIGATION SPLIT VIEW (With Responsive Collapsing)
    // ==========================================
    let split_view = adw::NavigationSplitView::new();
    split_view.set_min_sidebar_width(180.0);
    split_view.set_max_sidebar_width(280.0);
    split_view.set_sidebar_width_fraction(0.25);

    // Responsive Breakpoint (collapses split view when window width <= 760sp)
    let bp_condition = adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        760.0,
        adw::LengthUnit::Sp,
    );
    let bp = adw::Breakpoint::new(bp_condition);
    {
        let split = split_view.clone();
        bp.connect_apply(move |_| {
            split.set_collapsed(true);
        });
    }
    {
        let split = split_view.clone();
        bp.connect_unapply(move |_| {
            split.set_collapsed(false);
        });
    }
    window.add_breakpoint(bp);

    // Sidebar:
    let sidebar_toolbar = adw::ToolbarView::new();
    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.set_show_title(true);
    sidebar_header.set_show_end_title_buttons(split_view.is_collapsed());

    // Primary Menu in Sidebar Header (GNOME Standard PopoverMenu, no icons, zero CSS)
    let menu = gtk::gio::Menu::new();
    menu.append(Some("Restart Daemons"), Some("win.restart_daemons"));
    let section = gtk::gio::Menu::new();
    section.append(Some("About Pilot"), Some("win.about"));
    section.append(Some("Quit Pilot"), Some("win.quit_pilot"));
    menu.append_section(None, &section);

    let menu_btn = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .primary(true)
        .tooltip_text("Options")
        .build();
    sidebar_header.pack_end(&menu_btn);
    sidebar_toolbar.add_top_bar(&sidebar_header);

    // Window Actions for Menu
    let toast_c = toast_overlay.clone();
    let cfg_restart_c = config.clone();
    let sup_restart_c = supervisor.clone();
    let act_restart = gtk::gio::SimpleAction::new("restart_daemons", None);
    act_restart.connect_activate(move |_, _| {
        let cfg = cfg_restart_c.borrow();
        sup_restart_c.restart_all(cfg.device.enabled, cfg.voice.enabled);
        toast_c.add_toast(adw::Toast::new("Restarting background daemons..."));
    });
    window.add_action(&act_restart);

    let act_quit = gtk::gio::SimpleAction::new("quit_pilot", None);
    let app_quit = app.clone();
    act_quit.connect_activate(move |_, _| {
        app_quit.quit();
    });
    window.add_action(&act_quit);
    app.set_accels_for_action("win.quit_pilot", &["<Control>q"]);

    let win_ref_about = window.clone();
    let act_about = gtk::gio::SimpleAction::new("about", None);
    act_about.connect_activate(move |_, _| {
        let about = adw::AboutDialog::builder()
            .application_name("Pilot")
            .application_icon("io.github.irelandqlan.Pilot")
            .developer_name("irelandqlan")
            .version(env!("CARGO_PKG_VERSION"))
            .comments("Configure and customize your Bluetooth Chromecast remote for PC control and voice dictation on Linux.")
            .license_type(gtk::License::MitX11)
            .website("https://github.com/irelandqlan/pilot")
            .issue_url("https://github.com/irelandqlan/pilot/issues")
            .build();
        about.present(Some(&win_ref_about));
    });
    window.add_action(&act_about);

    // Sidebar ListBox (Nautilus style from Obelisk Launcher)
    let nav_list = gtk::ListBox::new();
    nav_list.set_selection_mode(if split_view.is_collapsed() {
        gtk::SelectionMode::None
    } else {
        gtk::SelectionMode::Single
    });
    nav_list.add_css_class("navigation-sidebar");

    fn create_sidebar_row(title: &str, icon_name: &str) -> gtk::ListBoxRow {
        let row = gtk::ListBoxRow::builder().activatable(true).build();

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_start(6)
            .margin_end(6)
            .margin_top(12)
            .margin_bottom(12)
            .build();

        let icon = gtk::Image::builder()
            .icon_name(icon_name)
            .pixel_size(16)
            .build();

        let label = gtk::Label::builder()
            .label(title)
            .halign(gtk::Align::Start)
            .build();

        content.append(&icon);
        content.append(&label);
        row.set_child(Some(&content));

        row
    }

    let nav_items = [
        ("general", "General", "preferences-system-symbolic"),
        ("mouse", "Mouse", "input-mouse-symbolic"),
        ("voice", "Voice", "audio-input-microphone-symbolic"),
        ("buttons", "Buttons", "input-keyboard-symbolic"),
    ];

    for (_id, label, icon) in nav_items {
        let row = create_sidebar_row(label, icon);
        nav_list.append(&row);
    }
    if !split_view.is_collapsed() {
        nav_list.select_row(nav_list.row_at_index(0).as_ref());
    }

    let sidebar_scroll = gtk::ScrolledWindow::new();
    sidebar_scroll.set_child(Some(&nav_list));
    sidebar_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    sidebar_scroll.set_vexpand(true);
    sidebar_scroll.set_propagate_natural_width(true);
    sidebar_toolbar.set_content(Some(&sidebar_scroll));

    let sidebar_page = adw::NavigationPage::new(&sidebar_toolbar, "Pilot");
    split_view.set_sidebar(Some(&sidebar_page));

    // Content:
    let content_toolbar = adw::ToolbarView::new();
    let content_header = adw::HeaderBar::new();
    // Do not disable start title buttons: allows the back button to automatically show when collapsed!
    content_toolbar.add_top_bar(&content_header);

    // Instant-apply auto-save (debounced 300ms for spin/text inputs, diff-based hot-reload)
    let status_refreshers: Rc<RefCell<Vec<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(Vec::new()));
    let pending_save_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));

    let flush_save: Rc<dyn Fn()> = {
        let saved_cfg = saved_config.clone();
        let curr_cfg = config.clone();
        let sup = supervisor.clone();
        let overlay_weak = toast_overlay.downgrade();
        let refreshers = status_refreshers.clone();
        let timer_slot = pending_save_timer.clone();

        Rc::new(move || {
            if let Some(id) = timer_slot.borrow_mut().take() {
                id.remove();
            }
            let old_cfg = saved_cfg.borrow().clone();
            let new_cfg = curr_cfg.borrow().clone();
            if old_cfg == new_cfg {
                return;
            }

            match save_config(&new_cfg) {
                Ok(_) => {
                    *saved_cfg.borrow_mut() = new_cfg.clone();
                    let plan = sup.apply_config_diff(&old_cfg, &new_cfg);
                    if plan.whisper_model_reloading {
                        if let Some(overlay) = overlay_weak.upgrade() {
                            let toast = adw::Toast::new("Reloading Whisper model…");
                            toast.set_timeout(2);
                            overlay.add_toast(toast);
                        }
                    }
                    if plan.needs_worker_action() {
                        let ref_list = refreshers.clone();
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(800),
                            move || {
                                for cb in ref_list.borrow().iter() {
                                    cb();
                                }
                            },
                        );
                    }
                }
                Err(e) => {
                    if let Some(overlay) = overlay_weak.upgrade() {
                        let toast = adw::Toast::new(&format!("Error saving config: {}", e));
                        overlay.add_toast(toast);
                    }
                }
            }
        })
    };

    let check_changes: Rc<dyn Fn()> = {
        let timer_slot = pending_save_timer.clone();
        let flush_c = flush_save.clone();
        Rc::new(move || {
            if let Some(id) = timer_slot.borrow_mut().take() {
                id.remove();
            }
            let slot_inner = timer_slot.clone();
            let flush_inner = flush_c.clone();
            let id = glib::timeout_add_local_once(
                std::time::Duration::from_millis(300),
                move || {
                    *slot_inner.borrow_mut() = None;
                    flush_inner();
                },
            );
            *timer_slot.borrow_mut() = Some(id);
        })
    };

    let content_stack = gtk::Stack::new();
    content_stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    // ==========================================
    // PAGE 1: GENERAL
    // ==========================================
    let page_general = adw::PreferencesPage::new();

    // Master Switch to Disable / Enable Remote Control
    let group_master = adw::PreferencesGroup::new();
    let switch_master = adw::SwitchRow::builder()
        .title("Enable Remote Controller")
        .subtitle("Allow the physical Chromecast remote to control mouse, media, and keys")
        .active(config.borrow().device.enabled)
        .build();
    group_master.add(&switch_master);

    // Service Daemons Group (With clean play/pause controls and spinner feedback)
    let group_services = adw::PreferencesGroup::builder()
        .title("Service Daemons")
        .description("Background daemons translating Bluetooth remote signals and speech")
        .build();

    // Helper to create daemon row with Play/Pause button
    fn create_daemon_row(
        title: &str,
        desc: &str,
        icon_name: &str,
        is_active_fn: Rc<dyn Fn() -> bool>,
        set_active_fn: Rc<dyn Fn(bool)>,
    ) -> (adw::ActionRow, Rc<dyn Fn()>) {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(desc)
            .build();
        let icon = gtk::Image::from_icon_name(icon_name);
        row.add_prefix(&icon);

        let status_label = gtk::Label::new(None);
        status_label.set_valign(gtk::Align::Center);
        status_label.add_css_class("dim-label");
        row.add_suffix(&status_label);

        let toggle_btn = gtk::Button::builder()
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        row.add_suffix(&toggle_btn);

        let s_label_c = status_label.clone();
        let t_btn_c = toggle_btn.clone();
        let is_act_c = is_active_fn.clone();
        let update_status = Rc::new(move || {
            let active = is_act_c();
            s_label_c.set_text(if active { "Running" } else { "Stopped" });
            t_btn_c.set_icon_name(if active {
                "media-playback-pause-symbolic"
            } else {
                "media-playback-start-symbolic"
            });
            t_btn_c.set_tooltip_text(Some(if active {
                "Stop daemon"
            } else {
                "Start daemon"
            }));
        });

        update_status();

        toggle_btn.connect_clicked({
            let btn_c = toggle_btn.clone();
            let u_c = update_status.clone();
            let s_label_c2 = status_label.clone();
            let is_act = is_active_fn.clone();
            let set_act = set_active_fn.clone();
            move |_| {
                let active = is_act();
                let new_state = !active;

                let spinner = gtk::Spinner::new();
                spinner.start();
                btn_c.set_child(Some(&spinner));
                btn_c.set_sensitive(false);
                s_label_c2.set_text(if new_state { "Starting..." } else { "Stopping..." });

                set_act(new_state);

                let btn_restore = btn_c.clone();
                let u_restore = u_c.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
                    btn_restore.set_child(None::<&gtk::Widget>);
                    btn_restore.set_sensitive(true);
                    u_restore();
                });
            }
        });

        (row, update_status)
    }

    let sup_remote = supervisor.clone();
    let sup_remote_set = supervisor.clone();
    let (row_remote, update_remote) = create_daemon_row(
        "Remote Controller Daemon",
        "Translates Bluetooth inputs into mouse moves and virtual keys",
        "input-gaming-symbolic",
        Rc::new(move || sup_remote.is_remote_running()),
        Rc::new(move |start| {
            if start {
                sup_remote_set.start_remote();
            } else {
                sup_remote_set.stop_remote();
            }
        }),
    );

    let sup_voice = supervisor.clone();
    let sup_voice_set = supervisor.clone();
    let (row_voice, update_voice) = create_daemon_row(
        "Voice Typing Daemon",
        "Runs GPU/CPU Whisper speech-to-text service on session D-Bus",
        "audio-input-microphone-symbolic",
        Rc::new(move || sup_voice.is_voice_running()),
        Rc::new(move |start| {
            if start {
                sup_voice_set.start_voice();
            } else {
                sup_voice_set.stop_voice();
            }
        }),
    );

    let sup_atv = supervisor.clone();
    let sup_atv_set = supervisor.clone();
    let (row_atv, update_atv) = create_daemon_row(
        "BLE Microphone (atvvoice)",
        "Streams remote microphone audio packets into PipeWire",
        "bluetooth-symbolic",
        Rc::new(move || sup_atv.is_atv_running()),
        Rc::new(move |start| {
            if start {
                sup_atv_set.start_atv();
            } else {
                sup_atv_set.stop_atv();
            }
        }),
    );

    // Register daemon status refresh callbacks for instant-apply updates
    {
        let mut refs = status_refreshers.borrow_mut();
        refs.push(update_remote.clone());
        refs.push(update_voice.clone());
        refs.push(update_atv.clone());
    }

    // Switch master toggle event (handled cleanly via instant-apply diff engine)
    switch_master.connect_active_notify({
        let cfg = config.clone();
        let flush = flush_save.clone();
        move |sw| {
            cfg.borrow_mut().device.enabled = sw.is_active();
            flush();
        }
    });

    // Optional GNOME Shell Extension status row (matches daemon row suffix alignment)
    let row_shell_ext = adw::ActionRow::builder()
        .title("GNOME Shell Extension")
        .subtitle("Optional companion for context-aware actions and native OSDs")
        .build();
    let ext_icon = gtk::Image::from_icon_name("application-x-addon-symbolic");
    row_shell_ext.add_prefix(&ext_icon);

    let ext_status_label = gtk::Label::new(None);
    ext_status_label.set_valign(gtk::Align::Center);
    ext_status_label.add_css_class("dim-label");
    row_shell_ext.add_suffix(&ext_status_label);

    let ext_refresh_btn = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular"])
        .tooltip_text("Check extension status")
        .build();
    row_shell_ext.add_suffix(&ext_refresh_btn);

    let update_shell_ext = {
        let lbl = ext_status_label.clone();
        Rc::new(move || {
            let available = crate::shell_bridge::is_extension_available();
            lbl.set_text(if available { "Connected" } else { "Not Installed" });
        })
    };
    update_shell_ext();

    ext_refresh_btn.connect_clicked({
        let u_ext = update_shell_ext.clone();
        move |_| {
            u_ext();
        }
    });

    group_services.add(&row_remote);
    group_services.add(&row_voice);
    group_services.add(&row_atv);
    group_services.add(&row_shell_ext);

    // General Behavior Group
    let group_behavior = adw::PreferencesGroup::builder()
        .title("Remote Behavior")
        .build();

    let initial_modes = get_available_modes(&config.borrow());
    let initial_labels: Vec<String> = initial_modes.iter().map(|m| get_mode_title(m)).collect();
    let initial_refs: Vec<&str> = initial_labels.iter().map(|s| s.as_str()).collect();
    let initial_mode_model = gtk::StringList::new(&initial_refs);

    let cur_init = &config.borrow().general.initial_mode;
    let initial_sel = initial_modes.iter().position(|m| m == cur_init).unwrap_or(0);

    let initial_mode_row = adw::ComboRow::builder()
        .title("Starting Layer")
        .subtitle("Select default active layer when background service starts")
        .model(&initial_mode_model)
        .selected(initial_sel as u32)
        .build();
    {
        let cfg = config.clone();
        let chk = check_changes.clone();
        initial_mode_row.connect_selected_notify(move |r| {
            let sel = r.selected() as usize;
            if let Ok(cfg_lock) = cfg.try_borrow() {
                let current_modes = get_available_modes(&cfg_lock);
                if let Some(target) = current_modes.get(sel) {
                    if cfg_lock.general.initial_mode != *target {
                        let target_clone = target.clone();
                        drop(cfg_lock);
                        if let Ok(mut mut_lock) = cfg.try_borrow_mut() {
                            mut_lock.general.initial_mode = target_clone;
                        }
                        chk();
                    }
                }
            }
        });
    }

    let long_press_row = adw::SpinRow::with_range(0.1, 2.0, 0.05);
    long_press_row.set_title("Long-Press Duration");
    long_press_row.set_subtitle("Hold time in seconds required to trigger secondary actions");
    long_press_row.set_value(config.borrow().general.long_press_threshold_sec);
    setup_reset_button(&long_press_row, 0.4, "Reset to recommended default (0.4s)", {
        let cfg = config.clone();
        let lp = long_press_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().general.long_press_threshold_sec = lp.value();
            chk();
        })
    });

    let osd_row = adw::SwitchRow::builder()
        .title("On-Screen Display")
        .subtitle("Show native GNOME OSD when switching layers (requires extension)")
        .active(config.borrow().general.osd_feedback)
        .build();
    osd_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().general.osd_feedback = r.is_active();
            chk();
        }
    });

    let notif_row = adw::SwitchRow::builder()
        .title("Desktop Notifications")
        .subtitle("Show notification banner when switching modes")
        .active(config.borrow().general.notifications)
        .build();
    notif_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().general.notifications = r.is_active();
            chk();
        }
    });

    let sound_row = adw::SwitchRow::builder()
        .title("Audio Feedback")
        .subtitle("Play sound chime when switching modes")
        .active(config.borrow().general.sound_feedback)
        .build();
    sound_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().general.sound_feedback = r.is_active();
            chk();
        }
    });

    let hide_on_close_row = adw::SwitchRow::builder()
        .title("Keep Running in Background")
        .subtitle("Closing the window hides Pilot to the background apps tray instead of quitting")
        .active(config.borrow().general.hide_on_close)
        .build();
    hide_on_close_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().general.hide_on_close = r.is_active();
            chk();
        }
    });

    group_behavior.add(&initial_mode_row);
    group_behavior.add(&long_press_row);
    group_behavior.add(&osd_row);
    group_behavior.add(&notif_row);
    group_behavior.add(&sound_row);
    group_behavior.add(&hide_on_close_row);

    // Expandable Advanced Hardware Group
    let group_advanced = adw::PreferencesGroup::new();
    let expander_advanced = adw::ExpanderRow::builder()
        .title("Advanced Hardware and Connection")
        .subtitle("Device name filter, exclusive device grabbing, and reconnect polling")
        .show_enable_switch(false)
        .expanded(false)
        .build();

    let pattern_row = adw::EntryRow::builder()
        .title("Remote Name Filter")
        .text(&config.borrow().device.name_pattern)
        .build();
    pattern_row.connect_text_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().device.name_pattern = r.text().to_string();
            chk();
        }
    });

    let grab_row = adw::SwitchRow::builder()
        .title("Exclusively Grab Remote")
        .subtitle("Hides physical remote buttons from other apps to prevent conflicting double-actions")
        .active(config.borrow().device.grab_device)
        .build();
    grab_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().device.grab_device = r.is_active();
            chk();
        }
    });

    let poll_row = adw::SpinRow::with_range(0.5, 10.0, 0.5);
    poll_row.set_title("Reconnect Poll Interval");
    poll_row.set_subtitle("Delay in seconds between automatic reconnect checks after Bluetooth sleep");
    poll_row.set_value(config.borrow().device.reconnect_poll_interval);
    setup_reset_button(&poll_row, 1.5, "Reset to recommended default (1.5s)", {
        let cfg = config.clone();
        let p = poll_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().device.reconnect_poll_interval = p.value();
            chk();
        })
    });

    expander_advanced.add_row(&pattern_row);
    expander_advanced.add_row(&grab_row);
    expander_advanced.add_row(&poll_row);

    let expander_smart_apps = adw::ExpanderRow::builder()
        .title("Context-Aware Apps")
        .subtitle("Comma-separated WM classes for Smart OK and Smart Back (requires extension)")
        .show_enable_switch(false)
        .expanded(false)
        .build();

    let media_apps_row = adw::EntryRow::builder()
        .title("Media Player Apps")
        .text(&format_app_list(&config.borrow().general.media_apps))
        .build();
    let media_reset_btn = gtk::Button::builder()
        .icon_name("edit-undo-symbolic")
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .tooltip_text("Reset media player apps to defaults")
        .build();
    let update_media_reset = {
        let btn = media_reset_btn.clone();
        let row = media_apps_row.clone();
        Rc::new(move || {
            let is_diff = parse_app_list(&row.text()) != default_media_apps();
            btn.set_visible(is_diff);
            btn.set_sensitive(is_diff);
        })
    };
    update_media_reset();
    media_apps_row.add_suffix(&media_reset_btn);
    media_apps_row.connect_changed({
        let cfg = config.clone();
        let chk = check_changes.clone();
        let upd = update_media_reset.clone();
        move |r| {
            cfg.borrow_mut().general.media_apps = parse_app_list(&r.text());
            upd();
            chk();
        }
    });
    media_reset_btn.connect_clicked({
        let row = media_apps_row.clone();
        move |_| {
            row.set_text(&format_app_list(&default_media_apps()));
        }
    });

    let browser_apps_row = adw::EntryRow::builder()
        .title("Browser and File Manager Apps")
        .text(&format_app_list(&config.borrow().general.browser_apps))
        .build();
    let browser_reset_btn = gtk::Button::builder()
        .icon_name("edit-undo-symbolic")
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .tooltip_text("Reset browser and file manager apps to defaults")
        .build();
    let update_browser_reset = {
        let btn = browser_reset_btn.clone();
        let row = browser_apps_row.clone();
        Rc::new(move || {
            let is_diff = parse_app_list(&row.text()) != default_browser_apps();
            btn.set_visible(is_diff);
            btn.set_sensitive(is_diff);
        })
    };
    update_browser_reset();
    browser_apps_row.add_suffix(&browser_reset_btn);
    browser_apps_row.connect_changed({
        let cfg = config.clone();
        let chk = check_changes.clone();
        let upd = update_browser_reset.clone();
        move |r| {
            cfg.borrow_mut().general.browser_apps = parse_app_list(&r.text());
            upd();
            chk();
        }
    });
    browser_reset_btn.connect_clicked({
        let row = browser_apps_row.clone();
        move |_| {
            row.set_text(&format_app_list(&default_browser_apps()));
        }
    });

    expander_smart_apps.add_row(&media_apps_row);
    expander_smart_apps.add_row(&browser_apps_row);

    group_advanced.add(&expander_advanced);
    group_advanced.add(&expander_smart_apps);

    page_general.add(&group_master);
    page_general.add(&group_services);
    page_general.add(&group_behavior);
    page_general.add(&group_advanced);

    // ==========================================
    // PAGE 2: MOUSE
    // ==========================================
    let page_mouse = adw::PreferencesPage::new();

    let group_mouse = adw::PreferencesGroup::builder()
        .title("Cursor Dynamics and Acceleration")
        .description("Calibrate pointer velocity curve and wheel speed for couch navigation")
        .build();

    let base_speed_row = adw::SpinRow::with_range(1.0, 50.0, 1.0);
    base_speed_row.set_title("Base Speed");
    base_speed_row.set_subtitle("Starting cursor speed in pixels per tick when D-Pad is tapped");
    base_speed_row.set_value(config.borrow().mouse.base_speed);
    setup_reset_button(&base_speed_row, 12.0, "Reset to recommended default (12.0)", {
        let cfg = config.clone();
        let b = base_speed_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().mouse.base_speed = b.value();
            chk();
        })
    });

    let max_speed_row = adw::SpinRow::with_range(10.0, 150.0, 5.0);
    max_speed_row.set_title("Maximum Speed");
    max_speed_row.set_subtitle("Top cursor speed in pixels per tick during sustained holding");
    max_speed_row.set_value(config.borrow().mouse.max_speed);
    setup_reset_button(&max_speed_row, 75.0, "Reset to recommended default (75.0)", {
        let cfg = config.clone();
        let m = max_speed_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().mouse.max_speed = m.value();
            chk();
        })
    });

    let accel_row = adw::SpinRow::with_range(1.0, 2.5, 0.05);
    accel_row.set_title("Acceleration Multiplier");
    accel_row.set_subtitle("Speed ramp-up rate applied every tick while holding direction");
    accel_row.set_value(config.borrow().mouse.acceleration);
    setup_reset_button(&accel_row, 1.25, "Reset to recommended default (1.25)", {
        let cfg = config.clone();
        let a = accel_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().mouse.acceleration = a.value();
            chk();
        })
    });

    let poll_rate_row = adw::SpinRow::with_range(8.0, 32.0, 2.0);
    poll_rate_row.set_title("Poll Rate");
    poll_rate_row.set_subtitle("Cursor update interval in milliseconds (16 ms is ~60 FPS)");
    poll_rate_row.set_value(config.borrow().mouse.poll_rate_ms as f64);
    setup_reset_button(&poll_rate_row, 16.0, "Reset to recommended default (16ms)", {
        let cfg = config.clone();
        let p = poll_rate_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().mouse.poll_rate_ms = p.value() as u64;
            chk();
        })
    });

    let scroll_step_row = adw::SpinRow::with_range(1.0, 10.0, 1.0);
    scroll_step_row.set_title("Scroll Step Multiplier");
    scroll_step_row.set_subtitle("Lines scrolled per tick when scrolling feeds or web pages");
    scroll_step_row.set_value(config.borrow().mouse.scroll_step as f64);
    setup_reset_button(&scroll_step_row, 2.0, "Reset to recommended default (2.0)", {
        let cfg = config.clone();
        let s = scroll_step_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().mouse.scroll_step = s.value() as i64;
            chk();
        })
    });

    group_mouse.add(&base_speed_row);
    group_mouse.add(&max_speed_row);
    group_mouse.add(&accel_row);
    group_mouse.add(&poll_rate_row);
    group_mouse.add(&scroll_step_row);

    page_mouse.add(&group_mouse);

    // ==========================================
    // PAGE 3: VOICE
    // ==========================================
    let page_voice = adw::PreferencesPage::new();

    let group_voice = adw::PreferencesGroup::builder()
        .title("Whisper Speech-to-Text Engine")
        .description("Hardware-accelerated neural transcription for remote mic and global desktop hotkey")
        .build();

    let voice_enable_row = adw::SwitchRow::builder()
        .title("Enable Voice Dictation")
        .subtitle("Hold Google Assistant button on remote to speak and dictate")
        .active(config.borrow().voice.enabled)
        .build();
    voice_enable_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().voice.enabled = r.is_active();
            chk();
        }
    });

    let models = ["tiny.en", "base.en", "small.en", "medium.en", "large-v3"];
    let current_model = config.borrow().voice.model.clone();
    let model_idx = models.iter().position(|&m| m == current_model).unwrap_or(3);

    let model_row = adw::ComboRow::builder()
        .title("Whisper Model")
        .subtitle("Larger models improve accuracy at the cost of memory and speed")
        .model(&gtk::StringList::new(&models))
        .selected(model_idx as u32)
        .build();
    model_row.connect_selected_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            let idx = r.selected() as usize;
            if idx < models.len() {
                cfg.borrow_mut().voice.model = models[idx].to_string();
                chk();
            }
        }
    });

    let devices = ["cuda", "cpu"];
    let current_device = config.borrow().voice.device.clone();
    let device_idx = devices.iter().position(|&d| d == current_device).unwrap_or(0);

    let device_row = adw::ComboRow::builder()
        .title("Compute Device")
        .subtitle("Use CUDA for NVIDIA GPU acceleration or CPU as a fallback")
        .model(&gtk::StringList::new(&devices))
        .selected(device_idx as u32)
        .build();
    device_row.connect_selected_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            let idx = r.selected() as usize;
            if idx < devices.len() {
                cfg.borrow_mut().voice.device = devices[idx].to_string();
                chk();
            }
        }
    });

    let compute_types = ["float16", "int8", "int8_float16", "float32"];
    let current_ct = config.borrow().voice.compute_type.clone();
    let ct_idx = compute_types.iter().position(|&c| c == current_ct).unwrap_or(0);

    let compute_type_row = adw::ComboRow::builder()
        .title("Compute Precision")
        .subtitle("float16 is recommended for NVIDIA GPUs; int8 for CPU")
        .model(&gtk::StringList::new(&compute_types))
        .selected(ct_idx as u32)
        .build();
    compute_type_row.connect_selected_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            let idx = r.selected() as usize;
            if idx < compute_types.len() {
                cfg.borrow_mut().voice.compute_type = compute_types[idx].to_string();
                chk();
            }
        }
    });

    let spacing_row = adw::SwitchRow::builder()
        .title("Auto-Spacing")
        .subtitle("Append a trailing space after each dictation")
        .active(config.borrow().voice.auto_spacing)
        .build();
    spacing_row.connect_active_notify({
        let cfg = config.clone();
        let chk = check_changes.clone();
        move |r| {
            cfg.borrow_mut().voice.auto_spacing = r.is_active();
            chk();
        }
    });

    let min_dur_row = adw::SpinRow::with_range(0.1, 1.0, 0.05);
    min_dur_row.set_title("Minimum Voice Duration");
    min_dur_row.set_subtitle("Discard accidental audio bursts shorter than this duration in seconds");
    min_dur_row.set_value(config.borrow().voice.min_duration_sec);
    setup_reset_button(&min_dur_row, 0.35, "Reset to recommended default (0.35s)", {
        let cfg = config.clone();
        let md = min_dur_row.clone();
        let chk = check_changes.clone();
        Rc::new(move || {
            cfg.borrow_mut().voice.min_duration_sec = md.value();
            chk();
        })
    });

    group_voice.add(&voice_enable_row);
    group_voice.add(&model_row);
    group_voice.add(&device_row);
    group_voice.add(&compute_type_row);
    group_voice.add(&spacing_row);
    group_voice.add(&min_dur_row);

    page_voice.add(&group_voice);

    // ==========================================
    // PAGE 4: BUTTONS (Simulated Remote + Direct Edit Dialog)
    // ==========================================
    let page_buttons = adw::PreferencesPage::new();

    let group_buttons_main = adw::PreferencesGroup::new();

    // Layer Switcher for Buttons tab
    let switcher_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    switcher_box.set_halign(gtk::Align::Center);
    switcher_box.set_margin_bottom(8);
    switcher_box.set_margin_top(2);

    let is_rebuilding = Rc::new(std::cell::Cell::new(false));

    let init_modes = get_available_modes(&config.borrow());
    let init_labels: Vec<String> = init_modes.iter().map(|m| get_mode_title(m)).collect();
    let init_refs: Vec<&str> = init_labels.iter().map(|s| s.as_str()).collect();
    let layer_model = gtk::StringList::new(&init_refs);

    let start_mode = if init_modes.contains(&config.borrow().general.initial_mode) {
        config.borrow().general.initial_mode.clone()
    } else {
        init_modes[0].clone()
    };
    let start_sel = init_modes.iter().position(|m| m == &start_mode).unwrap_or(0);

    let layer_dropdown = gtk::DropDown::builder()
        .model(&layer_model)
        .selected(start_sel as u32)
        .enable_search(true)
        .valign(gtk::Align::Center)
        .tooltip_text("Active Layer")
        .build();
    layer_dropdown.set_size_request(200, -1);
    switcher_box.append(&layer_dropdown);

    // Add Layer Button
    let add_layer_btn = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add Layer")
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .build();
    switcher_box.append(&add_layer_btn);

    // Layer options menu (Rename / Change Icon / Duplicate / Delete)
    let layer_menu = gtk::gio::Menu::new();
    layer_menu.append(Some("Rename Current Layer…"), Some("win.rename_layer"));
    layer_menu.append(Some("Change Layer Icon…"), Some("win.change_layer_icon"));
    layer_menu.append(Some("Duplicate Current Layer"), Some("win.duplicate_layer"));
    layer_menu.append(Some("Delete Current Layer"), Some("win.delete_layer"));

    let layer_menu_btn = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&layer_menu)
        .tooltip_text("Layer Options")
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .build();
    switcher_box.append(&layer_menu_btn);

    group_buttons_main.add(&switcher_box);

    // Card Container for Simulated Remote
    let card_box = gtk::Box::new(gtk::Orientation::Vertical, 14);
    card_box.set_css_classes(&["card", "remote-card"]);
    card_box.set_halign(gtk::Align::Center);
    card_box.set_valign(gtk::Align::Start);
    card_box.set_margin_top(8);
    card_box.set_margin_bottom(12);

    // Testing Mode Switch Row
    let test_switch_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    test_switch_box.set_halign(gtk::Align::Fill);
    test_switch_box.set_hexpand(true);
    test_switch_box.set_margin_start(4);
    test_switch_box.set_margin_end(4);

    let test_switch_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    test_switch_text.set_hexpand(true);

    let test_switch_title = gtk::Label::builder()
        .label("Disable Actions for Testing")
        .halign(gtk::Align::Start)
        .css_classes(["heading", "body"])
        .build();
    let test_switch_desc = gtk::Label::builder()
        .label("Test remote inputs safely without triggering desktop shortcuts")
        .halign(gtk::Align::Start)
        .css_classes(["caption", "dim-label"])
        .build();
    test_switch_text.append(&test_switch_title);
    test_switch_text.append(&test_switch_desc);

    let test_switch = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(false)
        .build();

    test_switch_box.append(&test_switch_text);
    test_switch_box.append(&test_switch);
    card_box.append(&test_switch_box);

    let test_sep = gtk::Separator::new(gtk::Orientation::Horizontal);
    test_sep.set_margin_top(2);
    test_sep.set_margin_bottom(2);
    card_box.append(&test_sep);

    // Live Event Status Banner inside card
    let status_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status_box.set_halign(gtk::Align::Center);

    let status_icon = gtk::Image::from_icon_name("input-gaming-symbolic");
    status_icon.set_pixel_size(14);
    status_icon.set_css_classes(&["dim-label"]);

    let event_banner = gtk::Label::new(Some("Ready • Press physical remote buttons to test"));
    event_banner.set_css_classes(&["dim-label", "caption"]);

    status_box.append(&status_icon);
    status_box.append(&event_banner);
    card_box.append(&status_box);

    let is_test_mode = Arc::new(AtomicBool::new(false));
    let is_test_mode_clone = is_test_mode.clone();

    let banner_c = event_banner.clone();
    let icon_c = status_icon.clone();
    let toast_c = toast_overlay.clone();
    test_switch.connect_active_notify(move |sw| {
        let active = sw.is_active();
        is_test_mode_clone.store(active, Ordering::Relaxed);
        set_test_mode_active(active);
        if active {
            banner_c.set_text("Testing Mode Active — Remote actions are disabled");
            banner_c.remove_css_class("dim-label");
            banner_c.add_css_class("accent");
            icon_c.remove_css_class("dim-label");
            icon_c.add_css_class("accent");
            let toast = adw::Toast::new("Testing mode enabled: remote actions are disabled");
            toast.set_timeout(2);
            toast_c.add_toast(toast);
        } else {
            banner_c.set_text("Ready — Press physical remote buttons to test");
            banner_c.remove_css_class("accent");
            banner_c.add_css_class("dim-label");
            icon_c.remove_css_class("accent");
            icon_c.add_css_class("dim-label");
            let toast = adw::Toast::new("Testing mode disabled: remote actions are active");
            toast.set_timeout(2);
            toast_c.add_toast(toast);
        }
    });

    // Center layout: Simulated Remote + Side Volume Rocker
    let remote_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    remote_row.set_halign(gtk::Align::Center);
    remote_row.set_valign(gtk::Align::Center);

    let remote_container = gtk::Box::new(gtk::Orientation::Vertical, 12);
    remote_container.set_css_classes(&["remote-body"]);
    remote_container.set_valign(gtk::Align::Center);
    remote_container.set_halign(gtk::Align::Center);

    let mut button_widgets: HashMap<String, gtk::Button> = HashMap::new();

    // 1. D-Pad Circular Dish
    let dpad_grid = gtk::Grid::new();
    dpad_grid.set_css_classes(&["remote-dpad-dish"]);
    dpad_grid.set_halign(gtk::Align::Center);
    dpad_grid.set_row_spacing(1);
    dpad_grid.set_column_spacing(1);

    let btn_up = gtk::Button::builder()
        .icon_name("pan-up-symbolic")
        .css_classes(["flat", "remote-btn-dpad"])
        .tooltip_text("D-Pad Up (KEY_UP)")
        .build();
    button_widgets.insert("KEY_UP".into(), btn_up.clone());

    let btn_down = gtk::Button::builder()
        .icon_name("pan-down-symbolic")
        .css_classes(["flat", "remote-btn-dpad"])
        .tooltip_text("D-Pad Down (KEY_DOWN)")
        .build();
    button_widgets.insert("KEY_DOWN".into(), btn_down.clone());

    let btn_left = gtk::Button::builder()
        .icon_name("pan-start-symbolic")
        .css_classes(["flat", "remote-btn-dpad"])
        .tooltip_text("D-Pad Left (KEY_LEFT)")
        .build();
    button_widgets.insert("KEY_LEFT".into(), btn_left.clone());

    let btn_right = gtk::Button::builder()
        .icon_name("pan-end-symbolic")
        .css_classes(["flat", "remote-btn-dpad"])
        .tooltip_text("D-Pad Right (KEY_RIGHT)")
        .build();
    button_widgets.insert("KEY_RIGHT".into(), btn_right.clone());

    let btn_center = gtk::Button::builder()
        .css_classes(["remote-btn-center"])
        .tooltip_text("Center Select (KEY_SELECT)")
        .build();
    let center_dot = gtk::Image::from_icon_name("media-record-symbolic");
    center_dot.set_pixel_size(8);
    center_dot.set_css_classes(&["dim-label"]);
    btn_center.set_child(Some(&center_dot));
    button_widgets.insert("KEY_SELECT".into(), btn_center.clone());

    dpad_grid.attach(&btn_up, 1, 0, 1, 1);
    dpad_grid.attach(&btn_left, 0, 1, 1, 1);
    dpad_grid.attach(&btn_center, 1, 1, 1, 1);
    dpad_grid.attach(&btn_right, 2, 1, 1, 1);
    dpad_grid.attach(&btn_down, 1, 2, 1, 1);
    remote_container.append(&dpad_grid);

    // 2. Row 1: Back (Left) & Google Assistant (Right)
    let row_nav = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row_nav.set_halign(gtk::Align::Center);

    let btn_back = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .css_classes(["remote-btn-circle"])
        .tooltip_text("Back Button (KEY_BACK)")
        .build();
    button_widgets.insert("KEY_BACK".into(), btn_back.clone());

    let btn_assistant = gtk::Button::builder()
        .icon_name("google-assistant-symbolic")
        .css_classes(["remote-btn-circle", "remote-btn-assistant"])
        .tooltip_text("Google Assistant (Hardware Mic)\nStreams audio directly to Whisper for voice dictation\n(Click for Voice settings)")
        .build();
    button_widgets.insert("KEY_ASSISTANT".into(), btn_assistant.clone());
    button_widgets.insert("KEY_VOICECOMMAND".into(), btn_assistant.clone());

    row_nav.append(&btn_back);
    row_nav.append(&btn_assistant);
    remote_container.append(&row_nav);

    // 3. Row 2: Home (Left) & Mute (Right)
    let row_home_mute = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row_home_mute.set_halign(gtk::Align::Center);

    let btn_home = gtk::Button::builder()
        .icon_name("go-home-symbolic")
        .css_classes(["remote-btn-circle"])
        .tooltip_text("Home / Overview (KEY_HOMEPAGE)")
        .build();
    button_widgets.insert("KEY_HOMEPAGE".into(), btn_home.clone());

    let btn_mute = gtk::Button::builder()
        .icon_name("audio-volume-muted-symbolic")
        .css_classes(["remote-btn-circle"])
        .tooltip_text("Mute Button (KEY_MUTE)")
        .build();
    button_widgets.insert("KEY_MUTE".into(), btn_mute.clone());

    row_home_mute.append(&btn_home);
    row_home_mute.append(&btn_mute);
    remote_container.append(&row_home_mute);

    // 4. Row 3: YouTube (Left) & Netflix (Right)
    let row_apps = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row_apps.set_halign(gtk::Align::Center);

    let btn_yt = gtk::Button::builder()
        .icon_name("youtube-symbolic")
        .css_classes(["remote-btn-circle"])
        .tooltip_text("YouTube Button (KEY_KBDILLUMUP)")
        .build();
    button_widgets.insert("KEY_KBDILLUMUP".into(), btn_yt.clone());
    button_widgets.insert("KEY_CAMERA_ACCESS_DISABLE".into(), btn_yt.clone());
    button_widgets.insert("KEY_588".into(), btn_yt.clone());

    let btn_nf = gtk::Button::builder()
        .icon_name("netflix-symbolic")
        .css_classes(["remote-btn-circle"])
        .tooltip_text("Netflix Button (KEY_CAMERA_ACCESS_TOGGLE)")
        .build();
    button_widgets.insert("KEY_CAMERA_ACCESS_TOGGLE".into(), btn_nf.clone());
    button_widgets.insert("KEY_589".into(), btn_nf.clone());

    row_apps.append(&btn_yt);
    row_apps.append(&btn_nf);
    remote_container.append(&row_apps);

    // 5. Row 4: Power (Left), Mic Dash, TV/Input (Right)
    let bottom_tray = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    bottom_tray.set_css_classes(&["remote-bottom-tray"]);
    bottom_tray.set_halign(gtk::Align::Center);
    bottom_tray.set_valign(gtk::Align::Center);

    let btn_power = gtk::Button::builder()
        .icon_name("system-shutdown-symbolic")
        .css_classes(["remote-btn-circle-small"])
        .tooltip_text("Power Button (KEY_SCREENLOCK)")
        .build();
    button_widgets.insert("KEY_SCREENLOCK".into(), btn_power.clone());
    button_widgets.insert("KEY_COFFEE".into(), btn_power.clone());

    let mic_dash = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    mic_dash.set_css_classes(&["remote-mic-dash"]);
    mic_dash.set_valign(gtk::Align::Center);

    let btn_tv = gtk::Button::builder()
        .icon_name("input-tv-symbolic")
        .css_classes(["remote-btn-circle-small"])
        .tooltip_text("TV / Input (KEY_TV)")
        .build();
    button_widgets.insert("KEY_TV".into(), btn_tv.clone());

    bottom_tray.append(&btn_power);
    bottom_tray.append(&mic_dash);
    bottom_tray.append(&btn_tv);
    remote_container.append(&bottom_tray);

    remote_row.append(&remote_container);

    // 6. Side Edge: Volume Rocker
    let vol_rocker = gtk::Box::new(gtk::Orientation::Vertical, 0);
    vol_rocker.set_css_classes(&["linked", "remote-vol-rocker"]);
    vol_rocker.set_valign(gtk::Align::Start);
    vol_rocker.set_margin_top(88);
    vol_rocker.set_margin_start(4);

    let btn_vol_up = gtk::Button::builder()
        .icon_name("audio-volume-high-symbolic")
        .css_classes(["flat", "remote-vol-btn"])
        .tooltip_text("Volume Up (KEY_VOLUMEUP)")
        .build();
    button_widgets.insert("KEY_VOLUMEUP".into(), btn_vol_up.clone());

    let btn_vol_down = gtk::Button::builder()
        .icon_name("audio-volume-low-symbolic")
        .css_classes(["flat", "remote-vol-btn"])
        .tooltip_text("Volume Down (KEY_VOLUMEDOWN)")
        .build();
    button_widgets.insert("KEY_VOLUMEDOWN".into(), btn_vol_down.clone());

    vol_rocker.append(&btn_vol_up);
    vol_rocker.append(&btn_vol_down);
    remote_row.append(&vol_rocker);

    card_box.append(&remote_row);

    // Bottom hint inside card
    let click_caption = gtk::Label::new(Some("Click any remote button above to customize its actions"));
    click_caption.set_css_classes(&["dim-label", "caption"]);
    click_caption.set_halign(gtk::Align::Center);
    card_box.append(&click_caption);

    group_buttons_main.add(&card_box);
    page_buttons.add(&group_buttons_main);

    // Track active mode in buttons tab
    let active_mode = Rc::new(RefCell::new(start_mode.clone()));

    // Dynamic Tooltip Updater for all buttons
    let update_all_tooltips = {
        let cfg_rc = config.clone();
        let act_mode_rc = active_mode.clone();
        let btns = vec![
            (btn_center.clone(), "Center (Select / OK)", "KEY_SELECT"),
            (btn_up.clone(), "D-Pad Up", "KEY_UP"),
            (btn_down.clone(), "D-Pad Down", "KEY_DOWN"),
            (btn_left.clone(), "D-Pad Left", "KEY_LEFT"),
            (btn_right.clone(), "D-Pad Right", "KEY_RIGHT"),
            (btn_back.clone(), "Back Button", "KEY_BACK"),
            (btn_home.clone(), "Home Button", "KEY_HOMEPAGE"),
            (btn_mute.clone(), "Mute Button", "KEY_MUTE"),
            (btn_yt.clone(), "YouTube Button", "KEY_KBDILLUMUP"),
            (btn_nf.clone(), "Netflix Button", "KEY_CAMERA_ACCESS_TOGGLE"),
            (btn_power.clone(), "Power Button", "KEY_SCREENLOCK"),
            (btn_tv.clone(), "TV / Input Button", "KEY_TV"),
            (btn_vol_up.clone(), "Volume Up", "KEY_VOLUMEUP"),
            (btn_vol_down.clone(), "Volume Down", "KEY_VOLUMEDOWN"),
        ];

        Rc::new(move || {
            let mode = act_mode_rc.borrow().clone();
            let cfg = cfg_rc.borrow();
            let mode_label = get_mode_title(&mode);

            for (btn, name, code) in &btns {
                let (tap, lp, dt) = get_button_actions(&cfg, &mode, code);
                let mut text = format!("{} ({})\nLayer: {}", name, code, mode_label);
                if let Some(t) = tap {
                    text.push_str(&format!("\n• Tap: {}", format_action_label(&t)));
                } else {
                    text.push_str("\n• Tap: (Unassigned)");
                }
                if let Some(l) = lp {
                    text.push_str(&format!("\n• Hold: {}", format_action_label(&l)));
                }
                if let Some(d) = dt {
                    text.push_str(&format!("\n• Double-Tap: {}", format_action_label(&d)));
                }
                btn.set_tooltip_text(Some(&text));
            }
        })
    };

    update_all_tooltips();

    // Mode switch listener from DropDown
    {
        let act_mode_c = active_mode.clone();
        let cfg_c = config.clone();
        let u_tips = update_all_tooltips.clone();
        let is_reb = is_rebuilding.clone();
        layer_dropdown.connect_selected_notify(move |dd| {
            if is_reb.get() {
                return;
            }
            let sel = dd.selected() as usize;
            if let Ok(cfg_lock) = cfg_c.try_borrow() {
                let current_modes = get_available_modes(&cfg_lock);
                if let Some(target) = current_modes.get(sel) {
                    let target_clone = target.clone();
                    drop(cfg_lock);
                    if let Ok(mut lock) = act_mode_c.try_borrow_mut() {
                        *lock = target_clone;
                    }
                    u_tips();
                }
            }
        });
    }

    // Layer rebuild closure
    let rebuild_layers = {
        let cfg_rc = config.clone();
        let l_dropdown = layer_dropdown.clone();
        let l_model = layer_model.clone();
        let act_mode_rc = active_mode.clone();
        let init_mode_row_c = initial_mode_row.clone();
        let init_model_c = initial_mode_model.clone();
        let u_tips = update_all_tooltips.clone();
        let is_reb = is_rebuilding.clone();

        Rc::new(move || {
            is_reb.set(true);

            let modes = get_available_modes(&cfg_rc.borrow());
            let str_slices: Vec<String> = modes.iter().map(|m| get_mode_title(m)).collect();
            let str_refs: Vec<&str> = str_slices.iter().map(|s| s.as_str()).collect();

            l_model.splice(0, l_model.n_items(), &str_refs);

            init_model_c.splice(0, init_model_c.n_items(), &str_refs);
            let cur_init = &cfg_rc.borrow().general.initial_mode;
            let sel_init = modes.iter().position(|m| m == cur_init).unwrap_or(0);
            init_mode_row_c.set_selected(sel_init as u32);

            let target_mode = {
                let mut cur_act = act_mode_rc.borrow_mut();
                if !modes.contains(&*cur_act) {
                    *cur_act = modes[0].clone();
                }
                cur_act.clone()
            };

            let sel_target = modes.iter().position(|m| m == &target_mode).unwrap_or(0);
            l_dropdown.set_selected(sel_target as u32);

            is_reb.set(false);
            u_tips();
        })
    };

    // Add Layer Button Click Handler
    {
        let win_c = window.clone();
        let cfg_c = config.clone();
        let act_mode_c = active_mode.clone();
        let reb_c = rebuild_layers.clone();
        let chk_c = check_changes.clone();
        let toast_c = toast_overlay.clone();

        add_layer_btn.connect_clicked(move |_| {
            let entry = gtk::Entry::builder()
                .placeholder_text("Layer name (e.g. Gaming, Presentation)")
                .margin_start(12)
                .margin_end(12)
                .margin_top(8)
                .margin_bottom(8)
                .build();

            let dialog = adw::AlertDialog::builder()
                .heading("Add New Layer")
                .body("Create a new customizable button mapping layer:")
                .extra_child(&entry)
                .build();
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("add", "Add Layer");
            dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("add"));

            let cfg_add = cfg_c.clone();
            let act_mode_add = act_mode_c.clone();
            let reb_add = reb_c.clone();
            let chk_add = chk_c.clone();
            let toast_add = toast_c.clone();
            let entry_c = entry.clone();

            dialog.choose(&win_c, gtk::gio::Cancellable::NONE, move |choice| {
                if choice == "add" {
                    let raw = entry_c.text().trim().to_string();
                    let modes_len = cfg_add.borrow().mode.len();
                    let name = if raw.is_empty() {
                        format!("layer{}", modes_len + 1)
                    } else {
                        raw.to_lowercase().replace(' ', "_")
                    };

                    if cfg_add.borrow().mode.contains_key(&name) {
                        toast_add.add_toast(adw::Toast::new("A layer with that name already exists"));
                        return;
                    }

                    cfg_add
                        .borrow_mut()
                        .mode
                        .entry(name.clone())
                        .or_insert_with(|| toml::Value::Table(toml::Table::new()));

                    *act_mode_add.borrow_mut() = name.clone();
                    reb_add();
                    chk_add();
                    toast_add.add_toast(adw::Toast::new(&format!("Added {}", get_mode_title(&name))));
                }
            });
        });
    }

    // Rename Layer Window Action
    {
        let act_ren = gtk::gio::SimpleAction::new("rename_layer", None);
        let win_ren = window.clone();
        let cfg_ren = config.clone();
        let act_mode_ren = active_mode.clone();
        let reb_ren = rebuild_layers.clone();
        let chk_ren = check_changes.clone();
        let toast_ren = toast_overlay.clone();

        act_ren.connect_activate(move |_, _| {
            let cur = act_mode_ren.borrow().clone();
            let cur_title = get_mode_title(&cur);

            let entry = gtk::Entry::builder()
                .placeholder_text("New layer name")
                .text(&cur_title)
                .margin_start(12)
                .margin_end(12)
                .margin_top(8)
                .margin_bottom(8)
                .build();

            let dialog = adw::AlertDialog::builder()
                .heading("Rename Layer")
                .body(format!("Enter a new name for '{}':", cur_title))
                .extra_child(&entry)
                .build();
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("rename", "Rename");
            dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("rename"));

            let cfg_c = cfg_ren.clone();
            let act_c = act_mode_ren.clone();
            let reb_c = reb_ren.clone();
            let chk_c = chk_ren.clone();
            let toast_c = toast_ren.clone();
            let cur_key = cur.clone();
            let entry_c = entry.clone();

            dialog.choose(&win_ren, gtk::gio::Cancellable::NONE, move |choice| {
                if choice == "rename" {
                    let raw = entry_c.text().trim().to_string();
                    if raw.is_empty() {
                        return;
                    }
                    let new_key = raw.to_lowercase().replace(' ', "_");
                    if new_key == cur_key {
                        return;
                    }

                    if cfg_c.borrow().mode.contains_key(&new_key) {
                        toast_c.add_toast(adw::Toast::new("A layer with that name already exists"));
                        return;
                    }

                    if let Some(table) = cfg_c.borrow_mut().mode.remove(&cur_key) {
                        cfg_c.borrow_mut().mode.insert(new_key.clone(), table);
                    }

                    if cfg_c.borrow().general.initial_mode == cur_key {
                        cfg_c.borrow_mut().general.initial_mode = new_key.clone();
                    }

                    *act_c.borrow_mut() = new_key.clone();
                    reb_c();
                    chk_c();
                    toast_c.add_toast(adw::Toast::new(&format!("Renamed to {}", get_mode_title(&new_key))));
                }
            });
        });
        window.add_action(&act_ren);
    }

    // Change Layer Icon Window Action
    {
        let act_icon = gtk::gio::SimpleAction::new("change_layer_icon", None);
        let win_icon = window.clone();
        let cfg_icon = config.clone();
        let act_mode_icon = active_mode.clone();
        let chk_icon = check_changes.clone();
        let toast_icon = toast_overlay.clone();

        act_icon.connect_activate(move |_, _| {
            let cur = act_mode_icon.borrow().clone();
            let cur_title = get_mode_title(&cur);
            let cur_icon = get_mode_icon(&cfg_icon.borrow(), &cur);

            let preview_icon = gtk::Image::builder()
                .icon_name(&cur_icon)
                .pixel_size(48)
                .margin_top(8)
                .margin_bottom(8)
                .halign(gtk::Align::Center)
                .build();

            let entry = gtk::Entry::builder()
                .placeholder_text("Icon name (e.g. applications-multimedia-symbolic)")
                .text(&cur_icon)
                .margin_start(12)
                .margin_end(12)
                .margin_top(4)
                .margin_bottom(8)
                .build();

            let presets = [
                ("applications-multimedia-symbolic", "Media"),
                ("input-mouse-symbolic", "Mouse"),
                ("input-gaming-symbolic", "Gaming"),
                ("video-display-symbolic", "Display"),
                ("audio-speakers-symbolic", "Audio"),
                ("input-keyboard-symbolic", "Keyboard"),
                ("preferences-desktop-remote-desktop-symbolic", "Remote"),
                ("io.github.irelandqlan.Pilot", "Pilot"),
            ];

            let flowbox = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .max_children_per_line(4)
                .min_children_per_line(4)
                .row_spacing(6)
                .column_spacing(6)
                .halign(gtk::Align::Center)
                .margin_bottom(8)
                .build();

            for (icon_name, tooltip) in presets {
                let btn = gtk::Button::builder()
                    .icon_name(icon_name)
                    .tooltip_text(tooltip)
                    .css_classes(["flat"])
                    .build();
                let entry_c = entry.clone();
                let preview_c = preview_icon.clone();
                let iname = icon_name.to_string();
                btn.connect_clicked(move |_| {
                    entry_c.set_text(&iname);
                    preview_c.set_icon_name(Some(&iname));
                });
                flowbox.append(&btn);
            }

            {
                let preview_c = preview_icon.clone();
                entry.connect_text_notify(move |e| {
                    let text = e.text().trim().to_string();
                    if !text.is_empty() {
                        preview_c.set_icon_name(Some(&text));
                    }
                });
            }

            let content_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
            content_box.append(&preview_icon);
            content_box.append(&flowbox);
            content_box.append(&entry);

            let dialog = adw::AlertDialog::builder()
                .heading("Change Layer Icon")
                .body(format!("Select or enter an icon for '{}':", cur_title))
                .extra_child(&content_box)
                .build();
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("save", "Save");
            dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("save"));

            let cfg_c = cfg_icon.clone();
            let chk_c = chk_icon.clone();
            let toast_c = toast_icon.clone();
            let cur_key = cur.clone();
            let entry_c = entry.clone();

            dialog.choose(&win_icon, gtk::gio::Cancellable::NONE, move |choice| {
                if choice == "save" {
                    let new_icon = entry_c.text().trim().to_string();
                    if new_icon.is_empty() {
                        return;
                    }

                    if let Some(table) = cfg_c
                        .borrow_mut()
                        .mode
                        .get_mut(&cur_key)
                        .and_then(|v| v.as_table_mut())
                    {
                        table.insert("icon".to_string(), toml::Value::String(new_icon.clone()));
                    } else {
                        let mut table = toml::Table::new();
                        table.insert("icon".to_string(), toml::Value::String(new_icon.clone()));
                        cfg_c
                            .borrow_mut()
                            .mode
                            .insert(cur_key.clone(), toml::Value::Table(table));
                    }

                    chk_c();
                    toast_c.add_toast(adw::Toast::new(&format!(
                        "Icon updated for {}",
                        get_mode_title(&cur_key)
                    )));
                }
            });
        });
        window.add_action(&act_icon);
    }

    // Duplicate Layer Window Action
    {
        let act_dup = gtk::gio::SimpleAction::new("duplicate_layer", None);
        let cfg_dup = config.clone();
        let act_mode_dup = active_mode.clone();
        let reb_dup = rebuild_layers.clone();
        let chk_dup = check_changes.clone();
        let toast_dup = toast_overlay.clone();

        act_dup.connect_activate(move |_, _| {
            let cur = act_mode_dup.borrow().clone();
            let mut new_key = format!("{}_copy", cur);
            let mut counter = 2;
            while cfg_dup.borrow().mode.contains_key(&new_key) {
                new_key = format!("{}_copy{}", cur, counter);
                counter += 1;
            }

            let table = cfg_dup
                .borrow()
                .mode
                .get(&cur)
                .cloned()
                .unwrap_or_else(|| toml::Value::Table(toml::Table::new()));

            cfg_dup.borrow_mut().mode.insert(new_key.clone(), table);
            *act_mode_dup.borrow_mut() = new_key.clone();
            reb_dup();
            chk_dup();
            toast_dup.add_toast(adw::Toast::new(&format!("Duplicated into {}", get_mode_title(&new_key))));
        });
        window.add_action(&act_dup);
    }

    // Delete Layer Window Action
    {
        let act_del = gtk::gio::SimpleAction::new("delete_layer", None);
        let win_del = window.clone();
        let cfg_del = config.clone();
        let act_mode_del = active_mode.clone();
        let reb_del = rebuild_layers.clone();
        let chk_del = check_changes.clone();
        let toast_del = toast_overlay.clone();

        act_del.connect_activate(move |_, _| {
            let cur = act_mode_del.borrow().clone();
            let modes = get_available_modes(&cfg_del.borrow());
            if modes.len() <= 1 {
                toast_del.add_toast(adw::Toast::new("Cannot delete the only remaining layer"));
                return;
            }

            let dialog = adw::AlertDialog::builder()
                .heading("Delete Layer?")
                .body(format!(
                    "Are you sure you want to delete '{}'? All button mappings in this layer will be removed.",
                    get_mode_title(&cur)
                ))
                .build();
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("delete", "Delete");
            dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));

            let cfg_del_conf = cfg_del.clone();
            let act_mode_del_conf = act_mode_del.clone();
            let reb_del_conf = reb_del.clone();
            let chk_del_conf = chk_del.clone();
            let toast_del_conf = toast_del.clone();
            let cur_del = cur.clone();

            dialog.choose(&win_del, gtk::gio::Cancellable::NONE, move |choice| {
                if choice == "delete" {
                    cfg_del_conf.borrow_mut().mode.remove(&cur_del);
                    let remaining = get_available_modes(&cfg_del_conf.borrow());
                    *act_mode_del_conf.borrow_mut() = remaining[0].clone();
                    reb_del_conf();
                    chk_del_conf();
                    toast_del_conf.add_toast(adw::Toast::new(&format!("Deleted {}", get_mode_title(&cur_del))));
                }
            });
        });
        window.add_action(&act_del);
    }

    // Function to open direct edit dialog for a specific button
    fn open_button_edit_dialog(
        parent_win: &adw::ApplicationWindow,
        btn_def: ButtonOption,
        mode_name: &str,
        cfg_ref: Rc<RefCell<AppConfig>>,
        toast_overlay_c: adw::ToastOverlay,
        chk_changes: Rc<dyn Fn()>,
        on_saved: Rc<dyn Fn()>,
    ) {
        let mode_title = get_mode_title(mode_name);
        let dialog = adw::PreferencesDialog::builder()
            .title(format!("{} — {}", btn_def.name, mode_title))
            .build();

        let page = adw::PreferencesPage::new();
        let group = adw::PreferencesGroup::builder()
            .title("Configure Button Triggers")
            .description(format!(
                "Customize what {} does when tapped, held, or double-tapped in {}.",
                btn_def.name, mode_title
            ))
            .build();

        let (cur_tap, cur_lp, cur_dt) =
            get_button_actions(&cfg_ref.borrow(), mode_name, btn_def.key_code);

        let mut preset_items: Vec<(String, String)> = Vec::new();
        for p in ACTION_PRESETS {
            preset_items.push((p.name.to_string(), p.action_val.to_string()));
        }
        let all_modes = get_available_modes(&cfg_ref.borrow());
        for m in &all_modes {
            if m != mode_name {
                preset_items.push((
                    format!("Switch to {}", get_mode_title(m)),
                    format!("action:switch_mode:{}", m),
                ));
            }
        }

        let mut preset_labels: Vec<String> = Vec::new();
        preset_labels.push("(None / Unassigned)".to_string());
        for (name, _) in &preset_items {
            preset_labels.push(name.clone());
        }
        preset_labels.push("Custom Action / Command...".to_string());
        let custom_idx = (preset_labels.len() - 1) as u32;

        let str_list = gtk::StringList::new(
            &preset_labels
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>(),
        );

        let create_trigger_row = |title: &'static str, subtitle: &'static str, current_val: Option<String>| {
            let expander = adw::ExpanderRow::builder()
                .title(title)
                .subtitle(subtitle)
                .show_enable_switch(false)
                .expanded(current_val.is_some())
                .build();

            let initial_idx = match &current_val {
                None => 0,
                Some(v) => {
                    if let Some(pos) = preset_items.iter().position(|(_, val)| val == v.as_str()) {
                        (pos + 1) as u32
                    } else {
                        custom_idx
                    }
                }
            };

            let combo = adw::ComboRow::builder()
                .title("Preset")
                .model(&str_list)
                .selected(initial_idx)
                .build();

            let initial_text = current_val.unwrap_or_default();
            let entry = adw::EntryRow::builder()
                .title("Action String")
                .text(&initial_text)
                .visible(initial_idx == custom_idx)
                .build();

            let entry_c = entry.clone();
            let items_c = preset_items.clone();
            combo.connect_selected_notify(move |c| {
                let sel = c.selected();
                if sel == 0 {
                    entry_c.set_visible(false);
                    entry_c.set_text("");
                } else if sel == custom_idx {
                    entry_c.set_visible(true);
                } else {
                    entry_c.set_visible(false);
                    let p_idx = (sel - 1) as usize;
                    if p_idx < items_c.len() {
                        entry_c.set_text(&items_c[p_idx].1);
                    }
                }
            });

            expander.add_row(&combo);
            expander.add_row(&entry);

            let combo_c = combo.clone();
            let entry_c2 = entry.clone();
            let items_c2 = preset_items.clone();
            let get_val = move || -> Option<String> {
                let sel = combo_c.selected();
                if sel == 0 {
                    None
                } else if sel == custom_idx {
                    let text = entry_c2.text().trim().to_string();
                    if text.is_empty() {
                        None
                    } else {
                        Some(text)
                    }
                } else {
                    let p_idx = (sel - 1) as usize;
                    items_c2.get(p_idx).map(|(_, val)| val.clone())
                }
            };

            (expander, get_val)
        };

        let (row_tap, get_tap) = create_trigger_row("Tap Action", "Triggers upon a single click", cur_tap);
        let (row_lp, get_lp) = create_trigger_row(
            "Long-Press / Hold Action",
            "Triggers when holding button beyond threshold",
            cur_lp,
        );
        let (row_dt, get_dt) = create_trigger_row("Double-Tap Action", "Triggers upon a rapid double-tap", cur_dt);

        group.add(&row_tap);
        group.add(&row_lp);
        group.add(&row_dt);

        let apply_row = adw::ActionRow::builder()
            .title("Apply Action Changes")
            .subtitle("Staged changes apply when clicking Save in the main window")
            .build();

        let btn_apply = gtk::Button::builder()
            .label("Apply")
            .css_classes(["suggested-action"])
            .valign(gtk::Align::Center)
            .build();
        apply_row.add_suffix(&btn_apply);
        group.add(&apply_row);

        let d_weak = dialog.downgrade();
        let mode_str = mode_name.to_string();
        let key_code = btn_def.key_code.to_string();
        let btn_name = btn_def.name.to_string();

        btn_apply.connect_clicked({
            let cfg_clone = cfg_ref.clone();
            let t_overlay = toast_overlay_c.clone();
            let chk = chk_changes.clone();
            let os = on_saved.clone();
            move |_| {
                let new_tap = get_tap();
                let new_lp = get_lp();
                let new_dt = get_dt();

                set_button_actions(
                    &mut cfg_clone.borrow_mut(),
                    &mode_str,
                    &key_code,
                    new_tap,
                    new_lp,
                    new_dt,
                );

                chk();
                os();

                let toast = adw::Toast::new(&format!("Updated actions for {}", btn_name));
                toast.set_timeout(2);
                t_overlay.add_toast(toast);

                if let Some(d) = d_weak.upgrade() {
                    d.close();
                }
            }
        });

        page.add(&group);
        dialog.add(&page);
        dialog.present(Some(parent_win));
    }

    // Connect remote button clicks directly to dialog
    let wire_btn_dialog = |btn: &gtk::Button, btn_opt: ButtonOption| {
        let p_win = window.clone();
        let cfg_c = config.clone();
        let act_mode_c = active_mode.clone();
        let t_overlay = toast_overlay.clone();
        let chk = check_changes.clone();
        let u_tips = update_all_tooltips.clone();

        btn.connect_clicked(move |_| {
            let cur_mode = act_mode_c.borrow().clone();
            open_button_edit_dialog(
                &p_win,
                btn_opt,
                &cur_mode,
                cfg_c.clone(),
                t_overlay.clone(),
                chk.clone(),
                u_tips.clone(),
            );
        });
    };

    // ==========================================
    // STACK PAGES & SIDEBAR SWITCHING
    // ==========================================
    content_stack.add_named(&page_general, Some("general"));
    content_stack.add_named(&page_mouse, Some("mouse"));
    content_stack.add_named(&page_voice, Some("voice"));
    content_stack.add_named(&page_buttons, Some("buttons"));

    content_toolbar.set_content(Some(&content_stack));
    let content_page = adw::NavigationPage::new(&content_toolbar, "General");
    split_view.set_content(Some(&content_page));

    // Handle sidebar activation / selection (gnome-control-center style)
    let activate_page = {
        let c_stack = content_stack.clone();
        let c_page = content_page.clone();
        let s_view = split_view.clone();
        let nav = nav_list.clone();
        Rc::new(move |idx: i32| {
            let (target_id, title) = match idx {
                0 => ("general", "General"),
                1 => ("mouse", "Mouse"),
                2 => ("voice", "Voice"),
                3 => ("buttons", "Buttons"),
                _ => ("general", "General"),
            };
            c_stack.set_visible_child_name(target_id);
            c_page.set_title(title);
            s_view.set_show_content(true);
            if s_view.is_collapsed() {
                nav.unselect_all();
            } else if let Some(r) = nav.row_at_index(idx) {
                if nav.selected_row().map(|sr| sr.index()) != Some(idx) {
                    nav.select_row(Some(&r));
                }
            }
        })
    };

    wire_btn_dialog(&btn_center, CONFIGURABLE_BUTTONS[0]);
    wire_btn_dialog(&btn_up, CONFIGURABLE_BUTTONS[1]);
    wire_btn_dialog(&btn_down, CONFIGURABLE_BUTTONS[2]);
    wire_btn_dialog(&btn_left, CONFIGURABLE_BUTTONS[3]);
    wire_btn_dialog(&btn_right, CONFIGURABLE_BUTTONS[4]);
    wire_btn_dialog(&btn_back, CONFIGURABLE_BUTTONS[5]);
    wire_btn_dialog(&btn_home, CONFIGURABLE_BUTTONS[6]);
    wire_btn_dialog(&btn_mute, CONFIGURABLE_BUTTONS[7]);
    wire_btn_dialog(&btn_yt, CONFIGURABLE_BUTTONS[8]);
    wire_btn_dialog(&btn_nf, CONFIGURABLE_BUTTONS[9]);
    wire_btn_dialog(&btn_power, CONFIGURABLE_BUTTONS[10]);
    wire_btn_dialog(&btn_tv, CONFIGURABLE_BUTTONS[11]);
    wire_btn_dialog(&btn_vol_up, CONFIGURABLE_BUTTONS[12]);
    wire_btn_dialog(&btn_vol_down, CONFIGURABLE_BUTTONS[13]);

    // Dedicated Voice Assistant button handler (cannot be bound to standard actions)
    btn_assistant.connect_clicked({
        let p_win = window.clone();
        let act_page = activate_page.clone();
        move |_| {
            let dialog = adw::AlertDialog::builder()
                .heading("Google Assistant / Voice")
                .body("This button controls the remote's hardware microphone over Bluetooth (BLE GATT voice service) and is dedicated to voice dictation with Whisper.\n\nBecause audio is streamed directly to the speech-to-text service, this button cannot be rebound to standard keyboard or media actions. Voice recognition, typing speed, and audio settings can be configured in the Voice settings tab.")
                .build();
            dialog.add_response("cancel", "Close");
            dialog.add_response("voice", "Voice Settings");
            dialog.set_response_appearance("voice", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("cancel"));
            dialog.choose(&p_win, gtk::gio::Cancellable::NONE, {
                let act_page = act_page.clone();
                move |choice| {
                    if choice == "voice" {
                        act_page(2);
                    }
                }
            });
        }
    });

    let act1 = activate_page.clone();
    nav_list.connect_row_activated(move |_, row| {
        act1(row.index());
    });

    let act2 = activate_page.clone();
    let s_view_sel = split_view.clone();
    nav_list.connect_row_selected(move |_, row| {
        if !s_view_sel.is_collapsed() {
            if let Some(r) = row {
                act2(r.index());
            }
        }
    });

    // Handle collapse & show-content state transitions
    let sb_hdr = sidebar_header.clone();
    let nav_col = nav_list.clone();
    let c_stack_col = content_stack.clone();
    split_view.connect_collapsed_notify(move |split| {
        let collapsed = split.is_collapsed();
        sb_hdr.set_show_end_title_buttons(collapsed);
        if collapsed {
            nav_col.set_selection_mode(gtk::SelectionMode::None);
            nav_col.unselect_all();
        } else {
            nav_col.set_selection_mode(gtk::SelectionMode::Single);
            let cur_page = c_stack_col.visible_child_name().unwrap_or_default();
            let idx = match cur_page.as_str() {
                "general" => 0,
                "mouse" => 1,
                "voice" => 2,
                "buttons" => 3,
                _ => 0,
            };
            if let Some(row) = nav_col.row_at_index(idx) {
                nav_col.select_row(Some(&row));
            }
        }
    });

    let nav_sc = nav_list.clone();
    split_view.connect_show_content_notify(move |split| {
        if split.is_collapsed() && !split.shows_content() {
            nav_sc.set_selection_mode(gtk::SelectionMode::None);
            nav_sc.unselect_all();
        }
    });

    toast_overlay.set_child(Some(&split_view));
    window.set_content(Some(&toast_overlay));

    // ==========================================
    // LIVE EVENT LISTENER THREAD (Unix Datagram)
    // ==========================================
    let (sender, receiver) = std::sync::mpsc::channel::<(String, i32)>();
    let socket_path = get_ui_socket_path();
    let is_running = Arc::new(AtomicBool::new(true));
    let is_running_clone = is_running.clone();

    thread::spawn(move || {
        let _ = fs::remove_file(&socket_path);
        let socket = match UnixDatagram::bind(&socket_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to bind UI live socket: {}", e);
                return;
            }
        };

        let mut buf = [0u8; 128];
        while is_running_clone.load(Ordering::Relaxed) {
            match socket.recv(&mut buf) {
                Ok(len) => {
                    if let Ok(msg) = std::str::from_utf8(&buf[..len]) {
                        if let Some((key, state_str)) = msg.split_once(':') {
                            let state: i32 = state_str.trim().parse().unwrap_or(0);
                            let _ = sender.send((key.trim().to_string(), state));
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let _ = fs::remove_file(&socket_path);
    });

    let btn_map_rc = Rc::new(button_widgets);
    let event_banner_rc = event_banner.clone();
    let is_test_mode_rc = is_test_mode.clone();

    glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
        while let Ok((key_name, state)) = receiver.try_recv() {
            let is_pressed = state == 1 || state == 2;
            let state_label = if is_pressed { "Pressed" } else { "Released" };
            let prefix = if is_test_mode_rc.load(Ordering::Relaxed) {
                "Test Event: "
            } else {
                "Last Remote Event: "
            };
            let display_name = match key_name.as_str() {
                "KEY_CAMERA_ACCESS_DISABLE" | "KEY_KBDILLUMUP" | "KEY_588" => "YouTube Button",
                "KEY_CAMERA_ACCESS_TOGGLE" | "KEY_589" => "Netflix Button",
                "KEY_HOMEPAGE" => "Home Button",
                "KEY_BACK" => "Back Button",
                "KEY_SELECT" | "KEY_OK" => "Center (Select) Button",
                "KEY_UP" => "D-Pad Up",
                "KEY_DOWN" => "D-Pad Down",
                "KEY_LEFT" => "D-Pad Left",
                "KEY_RIGHT" => "D-Pad Right",
                "KEY_MUTE" => "Mute Button",
                "KEY_SCREENLOCK" | "KEY_COFFEE" => "Power Button",
                "KEY_TV" => "TV / Input Button",
                "KEY_VOLUMEUP" => "Volume Up",
                "KEY_VOLUMEDOWN" => "Volume Down",
                other => other,
            };
            event_banner_rc.set_text(&format!(
                "{}{} ({})",
                prefix, display_name, state_label
            ));

            if let Some(btn) = btn_map_rc.get(&key_name) {
                if is_pressed {
                    btn.add_css_class("remote-btn-pressed");
                } else {
                    btn.remove_css_class("remote-btn-pressed");
                }
            }
        }
        glib::ControlFlow::Continue
    });

    // Window close behavior: flush any pending debounced save, then hide to background or quit
    {
        let cfg_c = config.clone();
        let app_c = app.clone();
        let flush_close = flush_save.clone();
        window.connect_close_request(move |win| {
            flush_close();
            let hide = cfg_c
                .try_borrow()
                .map(|c| c.general.hide_on_close)
                .unwrap_or(true);

            if hide {
                win.set_visible(false);
                glib::Propagation::Stop
            } else {
                app_c.quit();
                glib::Propagation::Proceed
            }
        });
    }

    // Clean up socket, test mode, and flush any pending debounced save on window destroy
    window.connect_destroy({
        let is_running_cleanup = is_running.clone();
        let flush_cleanup = flush_save.clone();
        move |_| {
            flush_cleanup();
            is_running_cleanup.store(false, Ordering::Relaxed);
            let sock_path = get_ui_socket_path();
            let _ = fs::remove_file(sock_path);
            set_test_mode_active(false);
        }
    });

    set_test_mode_active(false);
    window.present();
}
