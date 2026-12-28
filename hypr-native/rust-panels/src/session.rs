use crate::ui;
use gtk::{glib, prelude::*};

const ACTIONS: [(&str, &str, &[&str]); 5] = [
    ("Bloquear", "", &["loginctl", "lock-session"]),
    ("Suspender", "", &["systemctl", "suspend"]),
    ("Cerrar sesión", "", &["uwsm", "stop"]),
    ("Reiniciar", "", &["systemctl", "reboot"]),
    ("Apagar", "", &["systemctl", "poweroff"]),
];

fn tile(panel: &gtk::Box, icon: &str, tooltip: &str) -> gtk::Button {
    let label = gtk::Label::new(Some(icon));
    label.set_widget_name("session-icon");
    let button = gtk::Button::builder()
        .child(&label)
        .tooltip_text(tooltip)
        .build();
    button.set_widget_name("tile");
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    panel.append(&button);
    button
}

fn render(window: &gtk::ApplicationWindow, panel: &gtk::Box, confirm: Option<usize>) {
    while let Some(child) = panel.first_child() {
        panel.remove(&child);
    }
    if let Some(index) = confirm {
        let (title, icon, args) = ACTIONS[index];
        let cancel = tile(panel, "", "Cancelar");
        cancel.grab_focus();
        let (win, container) = (window.downgrade(), panel.downgrade());
        cancel.connect_clicked(move |_| {
            if let (Some(win), Some(container)) = (win.upgrade(), container.upgrade()) {
                render(&win, &container, None);
            }
        });
        let confirm = tile(panel, icon, title);
        let win = window.downgrade();
        confirm.connect_clicked(move |_| {
            if ui::launch(args)
                && let Some(win) = win.upgrade()
            {
                win.set_visible(false);
            }
        });
    } else {
        for (index, (title, icon, args)) in ACTIONS.into_iter().enumerate() {
            let button = tile(panel, icon, title);
            if index == 0 {
                button.grab_focus();
            }
            let (win, container) = (window.downgrade(), panel.downgrade());
            button.connect_clicked(move |_| {
                if let (Some(win), Some(container)) = (win.upgrade(), container.upgrade()) {
                    if index == 0 {
                        if ui::launch(args) {
                            win.set_visible(false);
                        }
                    } else {
                        render(&win, &container, Some(index));
                    }
                }
            });
        }
    }
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.set_orientation(gtk::Orientation::Horizontal);
    render(window, panel, None);
    let container = panel.downgrade();
    window.connect_map(move |_| {
        if let Some(first) = container.upgrade().and_then(|panel| panel.first_child()) {
            first.grab_focus();
        }
    });
    let container = panel.downgrade();
    window.connect_unmap(move |win| {
        let (win, container) = (win.downgrade(), container.clone());
        glib::idle_add_local_once(move || {
            if let (Some(win), Some(container)) = (win.upgrade(), container.upgrade()) {
                render(&win, &container, None);
            }
        });
    });
}
