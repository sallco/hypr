use crate::ui;
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, PartialEq, Debug)]
struct Input {
    source: String,
    port: Option<String>,
    label: String,
    selected: bool,
}

fn inputs(data: &serde_json::Value, default: &str) -> Vec<Input> {
    let mut results = Vec::new();
    for item in data.as_array().into_iter().flatten() {
        let Some(name) = item["name"].as_str() else {
            continue;
        };
        if name.ends_with(".monitor")
            || !item["monitor_of_sink"].is_null()
            || item["properties"]["device.class"] == "monitor"
        {
            continue;
        }
        let description = item["description"].as_str().unwrap_or(name);
        let mut add = |port: Option<&str>, label: &str| {
            results.push(Input {
                source: name.into(),
                port: port.map(str::to_owned),
                label: label.into(),
                selected: name == default
                    && (port.is_none() || port == item["active_port"].as_str()),
            });
        };
        if let Some(ports) = item["ports"].as_array().filter(|ports| !ports.is_empty()) {
            for port in ports {
                if let Some(name) = port["name"].as_str()
                    && (port["availability"] != "not available" || item["active_port"] == name)
                {
                    add(
                        Some(name),
                        port["description"].as_str().unwrap_or(description),
                    );
                }
            }
        } else {
            add(None, description);
        }
    }
    results
}

type Refresh = Rc<dyn Fn()>;

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let list = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .max_content_height(84)
        .propagate_natural_height(true)
        .child(&rows)
        .build();
    panel.append(&list);
    let status = ui::label("", "chosen");
    status.set_wrap(true);
    status.set_max_width_chars(36);
    status.set_visible(false);
    panel.append(&status);
    let busy = Rc::new(Cell::new(false));
    let cached = Rc::new(RefCell::new(Vec::new()));
    let weak = window.downgrade();
    let refresh: Refresh = Rc::new(move || {
        if busy.replace(true) {
            return;
        }
        let (busy, rows, status, weak, cached) = (
            busy.clone(),
            rows.clone(),
            status.clone(),
            weak.clone(),
            cached.clone(),
        );
        glib::spawn_future_local(async move {
            let (default, json) = futures_util::join!(
                ui::run("pactl", &["get-default-source"]),
                ui::run("pactl", &["-f", "json", "list", "sources"])
            );
            busy.set(false);
            if !weak.upgrade().is_some_and(|win| win.is_mapped()) {
                return;
            }
            let available = json
                .and_then(|data| serde_json::from_str(&data).ok())
                .map(|data| inputs(&data, default.as_deref().unwrap_or("").trim()))
                .unwrap_or_default();
            status.set_visible(available.is_empty());
            status.set_text("No hay entradas disponibles");
            if *cached.borrow() == available {
                return;
            }
            *cached.borrow_mut() = available.clone();
            while let Some(child) = rows.first_child() {
                rows.remove(&child);
            }
            for input in available {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let label = ui::label(&input.label, "input-name");
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_max_width_chars(24);
                let check = gtk::Image::from_icon_name("object-select-symbolic");
                check.set_opacity(if input.selected { 1.0 } else { 0.0 });
                row.append(&label);
                row.append(&check);
                let button = gtk::Button::builder().child(&row).tooltip_text(&input.label).build();
                button.add_css_class("choice");
                button.update_property(&[gtk::accessible::Property::Label(&input.label)]);
                if input.selected {
                    button.add_css_class("selected");
                    button.update_state(&[gtk::accessible::State::Selected(Some(true))]);
                }
                rows.append(&button);
                if input.selected {
                    continue;
                }
                let rows = rows.downgrade();
                let status = status.clone();
                button.connect_clicked(move |_| {
                    let (input, rows, status) = (input.clone(), rows.clone(), status.clone());
                    glib::spawn_future_local(async move {
                        if let Some(rows) = rows.upgrade() {
                            rows.set_sensitive(false);
                        }
                        let mut ok = true;
                        if let Some(port) = &input.port {
                            ok = ui::run("pactl", &["set-source-port", &input.source, port])
                                .await
                                .is_some();
                        }
                        if ok {
                            ok = ui::run("pactl", &["set-default-source", &input.source])
                                .await
                                .is_some();
                        }
                        if !ok {
                            status.set_text("No se pudo cambiar el micrófono");
                            status.set_visible(true);
                        }
                        if let Some(rows) = rows.upgrade() {
                            rows.set_sensitive(true);
                        }
                    });
                });
            }
        });
    });
    let listener = Rc::new(RefCell::new(None::<gio::Subprocess>));
    let stop = listener.clone();
    window.connect_unmap(move |_| {
        if let Some(job) = stop.take() {
            job.force_exit();
        }
    });
    window.connect_map(move |_| {
        refresh();
        let Some((job, stream)) = ui::audio_subscription() else {
            return;
        };
        *listener.borrow_mut() = Some(job);
        let refresh = refresh.clone();
        glib::spawn_future_local(async move {
            while let Ok(Some(event)) = stream.read_line_utf8_future(glib::Priority::DEFAULT).await
            {
                if [" on card ", " on source ", " on server "]
                    .iter()
                    .any(|part| event.contains(part))
                {
                    refresh();
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_ports_and_skips_monitors() {
        let json = serde_json::json!([
            {"name":"a","active_port":"headset","ports":[{"name":"headset"},{"name":"internal"}]},
            {"name":"a.monitor"}, {"name":"b","ports":[{"name":"none","availability":"not available"}]},
        ]);
        let list = inputs(&json, "a");
        assert_eq!(list.len(), 2);
        assert!(list[0].selected && !list[1].selected);
    }
}
