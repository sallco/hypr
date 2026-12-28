use crate::ui;
use gtk::{gio, glib, prelude::*};
use std::rc::Rc;

const PROFILES: [(&str, &str, [&str; 2]); 3] = [
    (
        "power-saver",
        "Ahorro",
        ["power-profile-power-saver-symbolic", "battery-good-symbolic"],
    ),
    (
        "balanced",
        "Equilibrado",
        ["power-profile-balanced-symbolic", "preferences-system-symbolic"],
    ),
    (
        "performance",
        "Rendimiento",
        ["power-profile-performance-symbolic", "go-up-symbolic"],
    ),
];

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.set_width_request(310);
    let header = ui::header("Energía");
    let battery = gtk::Label::new(None);
    header.append(&battery);
    panel.append(&header);
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 4);
    panel.append(&rows);
    let status = ui::label("", "chosen");
    panel.append(&status);
    let weak_rows = rows.downgrade();
    let refresh: Rc<Box<dyn Fn()>> = Rc::new_cyclic(|weak: &std::rc::Weak<Box<dyn Fn()>>| {
        let weak = weak.clone();
        let callback: Box<dyn Fn()> = Box::new(move || {
            let Some(rows) = weak_rows.upgrade() else {
                return;
            };
            if let Some(value) = std::fs::read_dir("/sys/class/power_supply")
                .ok()
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .find_map(|p| {
                    p.file_name()
                        .to_string_lossy()
                        .starts_with("BAT")
                        .then(|| std::fs::read_to_string(p.path().join("capacity")).ok())
                        .flatten()
                })
            {
                battery.set_text(&format!("{}%", value.trim()));
            }
            let (rows, status, weak) = (rows.clone(), status.clone(), weak.clone());
            glib::spawn_future_local(async move {
                let (list, active) = futures_util::join!(
                    ui::run("powerprofilesctl", &["list"]),
                    ui::run("powerprofilesctl", &["get"])
                );
                let (Some(list), Some(active)) = (list, active) else {
                    status.set_text("Servicio de energía no disponible");
                    return;
                };
                let active = active.trim();
                status.set_text("Perfil de energía del sistema");
                while let Some(child) = rows.first_child() {
                    rows.remove(&child);
                }
                for (profile, title, icons) in PROFILES {
                    if !list.lines().any(|line| {
                        line.trim().trim_start_matches('*').trim() == format!("{profile}:")
                    }) {
                        continue;
                    }
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                    row.append(&gtk::Image::from_gicon(&gio::ThemedIcon::from_names(&icons)));
                    row.append(&ui::label(title, "profile-label"));
                    if profile == active {
                        row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    let button = gtk::Button::builder().child(&row).build();
                    button.add_css_class("choice");
                    if profile == active {
                        button.add_css_class("selected");
                    }
                    rows.append(&button);
                    let (status, weak, rows) = (status.clone(), weak.clone(), rows.downgrade());
                    button.connect_clicked(move |_| {
                        let (status, weak, rows) = (status.clone(), weak.clone(), rows.clone());
                        glib::spawn_future_local(async move {
                            if let Some(rows) = rows.upgrade() {
                                rows.set_sensitive(false);
                            }
                            let ok = ui::run("powerprofilesctl", &["set", profile])
                                .await
                                .is_some();
                            if let Some(rows) = rows.upgrade() {
                                rows.set_sensitive(true);
                            }
                            if ok {
                                if let Some(refresh) = weak.upgrade() {
                                    refresh();
                                }
                            } else {
                                status.set_text("No se pudo cambiar el perfil");
                            }
                        });
                    });
                }
            });
        });
        callback
    });
    window.connect_map(move |_| refresh());
}

pub fn awake(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.set_orientation(gtk::Orientation::Horizontal);
    panel.set_spacing(22);
    panel.append(&ui::label("Mantener despierto", "month"));
    let toggle = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .tooltip_text("Evita atenuar, bloquear, apagar la pantalla y suspender por inactividad.")
        .build();
    toggle.update_property(&[gtk::accessible::Property::Label("Mantener despierto")]);
    panel.append(&toggle);
    let cmd = crate::config_root().join("scripts/idle");
    let window_path = cmd.clone();
    let control = toggle.clone();
    window.connect_map(move |_| {
        let (control, cmd) = (control.clone(), window_path.clone());
        control.set_sensitive(false);
        glib::spawn_future_local(async move {
            let state = ui::run(&cmd.to_string_lossy(), &["status"])
                .await
                .and_then(|value| serde_json::from_str::<serde_json::Value>(&value).ok());
            if let Some(state) = state {
                let active = state["class"] == "awake";
                control.set_state(active);
                control.set_active(active);
                control.set_sensitive(true);
            }
        });
    });
    toggle.connect_state_set(move |control, active| {
        if !control.is_sensitive() {
            return glib::Propagation::Proceed;
        }
        let (control, cmd) = (control.clone(), cmd.clone());
        control.set_sensitive(false);
        glib::spawn_future_local(async move {
            let ok = ui::run(&cmd.to_string_lossy(), &[if active { "on" } else { "off" }])
                .await
                .is_some();
            if ok {
                control.set_state(active);
            } else {
                control.set_active(control.state());
            }
            control.set_sensitive(true);
        });
        glib::Propagation::Stop
    });
}
