use crate::ui;
use gtk::{glib, prelude::*};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

fn devices(input: &str) -> BTreeMap<String, String> {
    input
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            if parts.next()? != "Device" {
                return None;
            }
            Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
        })
        .collect()
}

struct Bluetooth {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    rows: gtk::Box,
    radio: gtk::Button,
    refresh: gtk::Button,
    status: gtk::Label,
    active: Cell<bool>,
    busy: Cell<bool>,
}

impl Bluetooth {
    fn busy(&self, busy: bool) {
        self.busy.set(busy);
        self.radio.set_sensitive(!busy);
        self.refresh.set_sensitive(!busy);
        self.rows.set_sensitive(!busy);
    }

    fn load(self: &Rc<Self>) {
        if self.busy.get() {
            return;
        }
        self.busy(true);
        self.status.set_text("Buscando…");
        self.status.set_visible(true);
        let state = self.clone();
        glib::spawn_future_local(async move {
            let adapter = ui::run("bluetoothctl", &["show"]).await;
            let enabled = adapter
                .as_deref()
                .is_some_and(|output| output.contains("Powered: yes"));
            state.active.set(enabled);
            state
                .radio
                .set_label(if enabled { "Apagar" } else { "Encender" });
            while let Some(child) = state.rows.first_child() {
                state.rows.remove(&child);
            }
            if !enabled {
                state.status.set_text(if adapter.is_some() {
                    "Bluetooth apagado"
                } else {
                    "Adaptador no disponible"
                });
                state.busy(false);
                state.radio.set_sensitive(adapter.is_some());
                return;
            }
            let (paired, connected) = futures_util::join!(
                ui::run("bluetoothctl", &["devices", "Paired"]),
                ui::run("bluetoothctl", &["devices", "Connected"])
            );
            let connected = devices(connected.as_deref().unwrap_or(""));
            let all: BTreeMap<_, _> = devices(paired.as_deref().unwrap_or(""))
                .into_iter()
                .chain(connected.clone())
                .collect();
            state.status.set_visible(all.is_empty());
            state
                .status
                .set_text("Abre el gestor para emparejar un dispositivo");
            for (address, name) in all {
                let selected = connected.contains_key(&address);
                let button = gtk::Button::new();
                button.set_widget_name(if selected { "selected" } else { "profile" });
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let label = ui::label(&name, "device-name");
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                row.append(&label);
                row.append(&gtk::Label::new(Some(if selected {
                    "Conectado"
                } else {
                    "Vinculado"
                })));
                button.set_child(Some(&row));
                state.rows.append(&button);
                let weak = Rc::downgrade(&state);
                button.connect_clicked(move |_| {
                    if let Some(state) = weak.upgrade() {
                        state.apply(vec![
                            if selected { "disconnect" } else { "connect" }.into(),
                            address.clone(),
                        ]);
                    }
                });
            }
            state.busy(false);
        });
    }

    fn apply(self: &Rc<Self>, args: Vec<String>) {
        if self.busy.get() {
            return;
        }
        self.busy(true);
        self.status.set_text("Aplicando…");
        self.status.set_visible(true);
        let state = self.clone();
        glib::spawn_future_local(async move {
            let refs: Vec<_> = args.iter().map(String::as_str).collect();
            let ok = ui::run_with_timeout("25", "bluetoothctl", &refs)
                .await
                .is_some();
            state.busy(false);
            if !state.window.upgrade().is_some_and(|win| win.is_mapped()) {
                return;
            }
            if ok {
                state.load();
            } else {
                state.status.set_text("No se pudo completar la operación");
            }
        });
    }
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.set_width_request(350);
    let header = ui::header("Bluetooth");
    let radio = gtk::Button::with_label("Encender");
    let refresh = gtk::Button::with_label("Actualizar");
    header.append(&refresh);
    header.append(&radio);
    panel.append(&header);
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let list = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .max_content_height(325)
        .propagate_natural_height(true)
        .child(&rows)
        .build();
    panel.append(&list);
    let status = ui::label("", "chosen");
    status.set_wrap(true);
    panel.append(&status);
    let advanced = gtk::Button::with_label("Abrir gestor Bluetooth");
    let win = window.downgrade();
    advanced.connect_clicked(move |_| {
        if (ui::launch(&["overskride"]) || ui::launch(&["blueman-manager"]))
            && let Some(win) = win.upgrade()
        {
            win.set_visible(false);
        }
    });
    panel.append(&advanced);
    let state = Rc::new(Bluetooth {
        window: window.downgrade(),
        rows,
        status,
        radio: radio.clone(),
        refresh: refresh.clone(),
        active: Cell::new(false),
        busy: Cell::new(false),
    });
    let weak = Rc::downgrade(&state);
    refresh.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            state.load();
        }
    });
    let weak = Rc::downgrade(&state);
    radio.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            state.apply(vec![
                "power".into(),
                if state.active.get() { "off" } else { "on" }.into(),
            ]);
        }
    });
    window.connect_map(move |_| state.load());
}
