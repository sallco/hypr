use crate::{brightness, ui, volume};
use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

fn microphone_feedback(display: impl Fn(bool) + 'static) -> impl Fn() {
    let last = Rc::new(Cell::new(None));
    let pending = Rc::new(Cell::new(false));
    let reading = Rc::new(Cell::new(false));
    let display = Rc::new(display);
    move || {
        pending.set(true);
        if reading.replace(true) {
            return;
        }
        let (last, pending, reading, display) = (
            last.clone(),
            pending.clone(),
            reading.clone(),
            display.clone(),
        );
        glib::spawn_future_local(async move {
            // Events invalidate the snapshot. Only the latest confirmed state matters to the OSD.
            while pending.replace(false) {
                let state =
                    ui::run_with_timeout("1", "pactl", &["get-source-mute", "@DEFAULT_SOURCE@"])
                        .await;
                let muted = match state.as_deref().map(str::trim) {
                    Some("Mute: yes") => true,
                    Some("Mute: no") => false,
                    _ => {
                        last.set(None);
                        continue;
                    }
                };
                if !pending.get()
                    && last
                        .replace(Some(muted))
                        .is_some_and(|previous| previous != muted)
                {
                    display(muted);
                }
            }
            reading.set(false);
        });
    }
}

pub fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .resizable(false)
        .build();
    window.init_layer_shell();
    window.set_namespace(Some("native-osd"));
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_anchor(Edge::Bottom, true);
    window.set_margin(Edge::Bottom, 86);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 13);
    row.set_widget_name("pill");
    let icon = gtk::Image::new();
    icon.set_pixel_size(20);
    let label = gtk::Label::new(None);
    let progress = gtk::ProgressBar::new();
    progress.set_valign(gtk::Align::Center);
    progress.set_width_request(164);
    let percent = gtk::Label::new(None);
    percent.set_width_chars(4);
    percent.set_xalign(1.0);
    row.append(&icon);
    row.append(&label);
    row.append(&progress);
    row.append(&percent);
    window.set_child(Some(&row));
    let timer = Rc::new(RefCell::new(None::<glib::SourceId>));
    let weak = window.downgrade();
    let display = Rc::new(move |title: &str, symbol: &str, amount: Option<u32>| {
        let Some(window) = weak.upgrade() else { return };
        if let Some(timer) = timer.take() {
            timer.remove();
        }
        if title != "Brillo" {
            window.set_monitor(None::<&gdk::Monitor>);
        }
        icon.set_icon_name(Some(symbol));
        label.set_text(title);
        progress.set_visible(amount.is_some());
        percent.set_visible(amount.is_some());
        if let Some(amount) = amount {
            progress.set_fraction(f64::from(amount.min(100)) / 100.0);
            percent.set_text(&format!("{amount}%"));
        }
        window.set_visible(true);
        let (timer_ref, window) = (timer.clone(), window.downgrade());
        *timer.borrow_mut() = Some(glib::timeout_add_local_once(
            Duration::from_millis(1250),
            move || {
                timer_ref.take();
                if let Some(window) = window.upgrade() {
                    window.set_visible(false);
                }
            },
        ));
    });

    let change = gio::SimpleAction::new(
        brightness::CHANGE_ACTION,
        Some(glib::VariantTy::new("(su)").expect("brightness action type")),
    );
    let render = display.clone();
    let application = app.downgrade();
    let osd = window.downgrade();
    change.connect_activate(move |_, value| {
        let (Some(app), Some(window), Some((output, level))) = (
            application.upgrade(),
            osd.upgrade(),
            value.and_then(glib::Variant::get::<(String, u32)>),
        ) else {
            return;
        };
        let popup_open = app.windows().iter().any(|popup| {
            popup.is_mapped()
                && popup.namespace().as_deref() == Some("native-rust-popup-brightness")
                && brightness::output_name(popup).as_deref() == Some(output.as_str())
        });
        if popup_open {
            return;
        }
        let monitor = gdk::Display::default().and_then(|display| {
            display
                .monitors()
                .iter::<gdk::Monitor>()
                .flatten()
                .find(|monitor| monitor.connector().as_deref() == Some(output.as_str()))
        });
        if let Some(monitor) = monitor {
            window.set_monitor(Some(&monitor));
            render("Brillo", "display-brightness-symbolic", Some(level));
        }
    });
    app.add_action(&change);

    let render = display.clone();
    let refresh_microphone = microphone_feedback(move |muted| {
        if muted {
            render(
                "Micrófono silenciado",
                "microphone-sensitivity-muted-symbolic",
                None,
            );
        } else {
            render("Micrófono activo", "audio-input-microphone-symbolic", None);
        }
    });
    let weak = window.downgrade();
    glib::spawn_future_local(async move {
        let mut last = None;
        while weak.upgrade().is_some() {
            if let Some((_job, stream)) = ui::audio_subscription() {
                refresh_microphone();
                last = ui::run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
                    .await
                    .as_deref()
                    .and_then(volume::parse_level)
                    .or(last);
                while let Ok(Some(event)) =
                    stream.read_line_utf8_future(glib::Priority::DEFAULT).await
                {
                    if event.contains(" on source ") || event.contains(" on server ") {
                        refresh_microphone();
                    }
                    if !event.contains(" on sink ") && !event.contains(" on server ") {
                        continue;
                    }
                    let next = ui::run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).await;
                    let Some(level) = next.as_deref().and_then(volume::parse_level) else {
                        continue;
                    };
                    let recent_slider = std::fs::metadata(
                        glib::user_runtime_dir().join("hypr-native-volume-slider"),
                    )
                    .and_then(|metadata| metadata.modified())
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age < Duration::from_millis(650));
                    if last.is_some() && last != Some(level) && !recent_slider {
                        let icon = match (level.muted, level.percent) {
                            (true, _) | (_, 0) => "audio-volume-muted-symbolic",
                            (_, 1..=33) => "audio-volume-low-symbolic",
                            (_, 34..=66) => "audio-volume-medium-symbolic",
                            _ => "audio-volume-high-symbolic",
                        };
                        display(
                            if level.muted { "Silencio" } else { "Volumen" },
                            icon,
                            Some(if level.muted { 0 } else { level.percent }),
                        );
                    }
                    last = Some(level);
                }
            }
            glib::timeout_future_seconds(3).await;
        }
    });
    // GtkApplication holds the hidden OSD until the desktop service stops.
}
