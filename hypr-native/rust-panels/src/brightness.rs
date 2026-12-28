use crate::ui;
use gtk::{gio, glib, prelude::*};
use gtk4_layer_shell::LayerShell;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

pub const CHANGE_ACTION: &str = "brightness-changed";

pub fn output_name(window: &impl IsA<gtk::Window>) -> Option<String> {
    window.monitor()?.connector().map(|name| name.to_string())
}

async fn control(action: &str, output: &str, value: Option<u32>) -> Option<u32> {
    let script = crate::config_root().join("scripts/brightness.py");
    let mut args = [script.to_str()?, action, "--output", output].to_vec();
    let value = value.map(|level| level.to_string());
    if let Some(value) = value.as_deref() {
        // argparse expects the optional level before --output.
        args.insert(2, value);
    }
    ui::run("python", &args).await?.trim().parse().ok()
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.add_css_class("level-panel");
    let label = gtk::Label::new(Some("—"));
    label.set_widget_name("chosen");
    label.update_property(&[gtk::accessible::Property::Label("Brillo")]);
    let slider = ui::level_slider(0.0);
    slider.update_property(&[gtk::accessible::Property::Label("Nivel de brillo")]);
    let icon = gtk::Image::from_icon_name("display-brightness-symbolic");
    icon.add_css_class("level-icon");
    panel.append(&label);
    panel.append(&slider);
    panel.append(&icon);

    let updating = Rc::new(Cell::new(false));
    let pending = Rc::new(RefCell::new(None::<(String, u32)>));
    let writing = Rc::new(Cell::new(false));
    let render = {
        let (updating, label, slider) = (updating.clone(), label.clone(), slider.clone());
        move |level: Option<u32>| {
            slider.set_sensitive(level.is_some());
            slider.set_tooltip_text(
                level
                    .is_none()
                    .then_some("Brillo no disponible en esta pantalla"),
            );
            if let Some(level) = level {
                updating.set(true);
                slider.set_value(f64::from(level));
                label.set_text(&format!("{level}%"));
                updating.set(false);
            } else {
                label.set_text("—");
            }
        }
    };

    let refresh = render.clone();
    window.connect_map(move |window| {
        refresh(None);
        let Some(output) = output_name(window) else {
            return;
        };
        let (refresh, weak) = (refresh.clone(), window.downgrade());
        glib::spawn_future_local(async move {
            let level = control("get", &output, None).await;
            if weak.upgrade().is_some_and(|window| {
                window.is_mapped() && output_name(&window).as_deref() == Some(output.as_str())
            }) {
                refresh(level);
            }
        });
    });

    if let Some(action) = window
        .application()
        .and_then(|app| app.lookup_action(CHANGE_ACTION))
        .and_downcast::<gio::SimpleAction>()
    {
        let (refresh, weak, writing) = (render.clone(), window.downgrade(), writing.clone());
        action.connect_activate(move |_, value| {
            let Some((output, level)) = value.and_then(glib::Variant::get::<(String, u32)>) else {
                return;
            };
            if !writing.get()
                && weak.upgrade().is_some_and(|window| {
                    window.is_mapped() && output_name(&window).as_deref() == Some(output.as_str())
                })
            {
                refresh(Some(level));
            }
        });
    }

    let timer = Rc::new(RefCell::new(None::<glib::SourceId>));
    let window = window.downgrade();
    slider.connect_value_changed(move |slider| {
        if updating.get() {
            return;
        }
        let Some(output) = window.upgrade().and_then(|window| output_name(&window)) else {
            return;
        };
        let level = slider.value().round() as u32;
        label.set_text(&format!("{level}%"));
        *pending.borrow_mut() = Some((output, level));
        if writing.get() {
            return;
        }
        if let Some(source) = timer.take() {
            source.remove();
        }
        let (writing, pending, render) = (writing.clone(), pending.clone(), render.clone());
        let (scheduled, weak) = (timer.clone(), window.clone());
        *timer.borrow_mut() = Some(glib::timeout_add_local_once(
            Duration::from_millis(30),
            move || {
                scheduled.take();
                writing.set(true);
                glib::spawn_future_local(async move {
                    loop {
                        let Some((output, level)) = pending.take() else {
                            break;
                        };
                        let confirmed = control("set", &output, Some(level)).await;
                        if pending.borrow().is_none()
                            && weak.upgrade().is_some_and(|window| {
                                window.is_mapped()
                                    && output_name(&window).as_deref() == Some(output.as_str())
                            })
                        {
                            render(confirmed);
                        }
                    }
                    writing.set(false);
                });
            },
        ));
    });
}
