use crate::ui;
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const SOURCE: &str = "@DEFAULT_AUDIO_SOURCE@";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub percent: u32,
    pub muted: bool,
}

pub fn parse_level(text: &str) -> Option<Level> {
    let mut fields = text.split_whitespace();
    if fields.next()? != "Volume:" {
        return None;
    }
    let value: f64 = fields.next()?.parse().ok()?;
    (value.is_finite() && value >= 0.0).then_some(Level {
        percent: (value * 100.0).round() as u32,
        muted: text.contains("[MUTED]"),
    })
}

struct Volume {
    target: &'static str,
    window: glib::WeakRef<gtk::ApplicationWindow>,
    label: gtk::Label,
    slider: gtk::Scale,
    mute: gtk::Button,
    job: RefCell<Option<gio::Subprocess>>,
    debounce: RefCell<Option<glib::SourceId>>,
    pending: Cell<Option<u32>>,
    writing: Cell<bool>,
    reading: Cell<bool>,
    updating: Cell<bool>,
}

impl Volume {
    fn visible(&self) -> bool {
        self.window.upgrade().is_some_and(|win| win.is_mapped())
    }

    fn refresh(self: &Rc<Self>) {
        if !self.visible()
            || self.writing.get()
            || self.pending.get().is_some()
            || self.reading.replace(true)
        {
            return;
        }
        let state = self.clone();
        glib::spawn_future_local(async move {
            let response = ui::run("wpctl", &["get-volume", state.target]).await;
            state.reading.set(false);
            if !state.visible() || state.writing.get() || state.pending.get().is_some() {
                return;
            }
            let level = response.as_deref().and_then(parse_level);
            state.slider.set_sensitive(level.is_some());
            state.mute.set_sensitive(level.is_some());
            let Some(level) = level else {
                state.label.set_text("Sin salida");
                return;
            };
            state.label.set_text(&format!("{}%", level.percent));
            let icon = match (level.muted, level.percent) {
                (true, _) => "audio-volume-muted-symbolic",
                (_, 0..=33) => "audio-volume-low-symbolic",
                (_, 34..=66) => "audio-volume-medium-symbolic",
                _ => "audio-volume-high-symbolic",
            };
            if state.target == SOURCE {
                let action = if level.muted { "Activar micrófono" } else { "Silenciar micrófono" };
                state.mute.set_tooltip_text(Some(action));
                state.mute.update_property(&[gtk::accessible::Property::Label(action)]);
            } else {
                state.mute.set_icon_name(icon);
            }
            if level.muted {
                state.mute.add_css_class("muted");
                state.slider.add_css_class("muted");
            } else {
                state.mute.remove_css_class("muted");
                state.slider.remove_css_class("muted");
            }
            state.updating.set(true);
            state.slider.set_value(f64::from(level.percent.min(100)));
            state.updating.set(false);
        });
    }

    fn watch(self: &Rc<Self>) {
        self.refresh();
        let Some((job, stream)) = ui::audio_subscription() else {
            return;
        };
        *self.job.borrow_mut() = Some(job);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(Some(line)) = stream.read_line_utf8_future(glib::Priority::DEFAULT).await {
                let Some(state) = weak.upgrade() else { break };
                if !state.visible() {
                    break;
                }
                if line.contains(if state.target == SOURCE {
                    " on source "
                } else {
                    " on sink "
                }) || line.contains(" on server ")
                {
                    state.refresh();
                }
            }
        });
    }

    fn set(self: &Rc<Self>, command: &'static str, value: String) {
        if self.writing.replace(true) {
            return;
        }
        let _ = std::fs::write(
            glib::user_runtime_dir().join("hypr-native-volume-slider"),
            [],
        );
        let state = self.clone();
        glib::spawn_future_local(async move {
            let result = ui::run("wpctl", &[command, state.target, &value]).await;
            state.writing.set(false);
            if state.debounce.borrow().is_none() && state.pending.get().is_some() {
                state.apply_slider();
            } else if result.is_some() {
                state.refresh();
            } else if state.visible() {
                state.label.set_text("Error de audio");
            }
        });
    }

    fn apply_slider(self: &Rc<Self>) {
        if !self.writing.get()
            && let Some(value) = self.pending.take()
        {
            self.set("set-volume", format!("{value}%"));
        }
    }
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box, microphone: bool) {
    let label = gtk::Label::new(None);
    label.set_widget_name("chosen");
    let levels = if microphone {
        panel.set_orientation(gtk::Orientation::Horizontal);
        let levels = gtk::Box::new(gtk::Orientation::Vertical, panel.spacing());
        panel.append(&levels);
        levels
    } else {
        panel.clone()
    };
    levels.add_css_class("level-panel");
    levels.append(&label);
    let mute = if microphone {
        ui::icon("microphone-sensitivity-muted-symbolic", "Silenciar micrófono")
    } else {
        ui::icon("audio-volume-medium-symbolic", "Silenciar o activar sonido")
    };
    let slider = ui::level_slider(0.0);
    slider.set_vexpand(microphone);
    slider.set_sensitive(false);
    slider.update_property(&[gtk::accessible::Property::Label(if microphone {
        "Nivel del micrófono"
    } else {
        "Nivel de salida"
    })]);
    mute.set_sensitive(false);
    let advanced = ui::icon("preferences-system-symbolic", "Configuración de audio");
    levels.append(&slider);
    if !microphone {
        levels.append(&mute);
        levels.append(&advanced);
    }

    let state = Rc::new(Volume {
        target: if microphone { SOURCE } else { SINK },
        window: window.downgrade(),
        label,
        slider: slider.clone(),
        mute: mute.clone(),
        job: RefCell::new(None),
        debounce: RefCell::new(None),
        pending: Cell::new(None),
        writing: Cell::new(false),
        reading: Cell::new(false),
        updating: Cell::new(false),
    });
    let weak = Rc::downgrade(&state);
    mute.connect_clicked(move |_| {
        let Some(state) = weak.upgrade() else { return };
        if microphone {
            glib::spawn_future_local(async move {
                let lock = glib::user_runtime_dir().join("hypr-native-mic-mute.lock");
                let result = ui::run_with_timeout(
                    "2",
                    "flock",
                    &["-F", &lock.to_string_lossy(), "pactl", "set-source-mute", "@DEFAULT_SOURCE@", "toggle"],
                ).await;
                if result.is_some() {
                    state.refresh();
                } else if state.visible() {
                    state.label.set_text("Error de audio");
                }
            });
        } else {
            state.set("set-mute", "toggle".into());
        }
    });
    let weak = Rc::downgrade(&state);
    slider.connect_value_changed(move |slider| {
        let Some(state) = weak.upgrade() else { return };
        if state.updating.get() {
            return;
        }
        let value = slider.value().round() as u32;
        state.label.set_text(&format!("{value}%"));
        state.pending.set(Some(value));
        if let Some(timer) = state.debounce.take() {
            timer.remove();
        }
        let weak = Rc::downgrade(&state);
        *state.debounce.borrow_mut() = Some(glib::timeout_add_local_once(
            std::time::Duration::from_millis(40),
            move || {
                if let Some(state) = weak.upgrade() {
                    state.debounce.take();
                    state.apply_slider();
                }
            },
        ));
    });
    advanced.connect_clicked(move |_| {
        ui::launch(if microphone {
            &["pwvucontrol", "--tab=3"]
        } else {
            &["pavucontrol"]
        });
    });
    if microphone {
        let inputs = gtk::Box::new(gtk::Orientation::Vertical, panel.spacing());
        inputs.add_css_class("microphone-inputs");
        levels.add_css_class("microphone-level");
        inputs.append(&ui::header("Entradas"));
        panel.append(&inputs);
        crate::microphone::build(window, &inputs);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        actions.set_halign(gtk::Align::End);
        advanced.set_tooltip_text(Some("Abrir entradas en Pwvucontrol"));
        actions.append(&mute);
        actions.append(&advanced);
        inputs.append(&actions);
    }
    let close = state.clone();
    window.connect_unmap(move |_| {
        if let Some(job) = close.job.take() {
            job.force_exit();
        }
        if let Some(timer) = close.debounce.take() {
            timer.remove();
        }
        close.apply_slider();
    });
    window.connect_map(move |_| state.watch());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_muted_levels_without_losing_volume() {
        assert_eq!(
            parse_level("Volume: 0.80 [MUTED]"),
            Some(Level {
                percent: 80,
                muted: true
            })
        );
        assert_eq!(parse_level("Volume: NaN"), None);
    }
}
