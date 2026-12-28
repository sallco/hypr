mod bluetooth;
mod brightness;
mod calendar;
mod energy;
mod microphone;
mod music;
mod osd;
mod session;
mod ui;
mod volume;
mod wifi;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

const APP_ID: &str = "local.hyprnative.panels";
const MODES: &[&str] = &[
    "calendar",
    "volume",
    "brightness",
    "wifi",
    "microphone",
    "bluetooth",
    "awake",
    "energy",
    "music",
    "session",
];
const TOP_MARGIN: i32 = 9;
const SCREEN_MARGIN: i32 = 8;

type Panels = Rc<RefCell<HashMap<String, gtk::ApplicationWindow>>>;

fn cursor_position() -> Option<(i32, i32)> {
    let socket = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?)
        .join(".socket.sock");
    let mut connection = UnixStream::connect(socket).ok()?;
    let timeout = Some(Duration::from_millis(25));
    connection.set_read_timeout(timeout).ok()?;
    connection.set_write_timeout(timeout).ok()?;
    connection.write_all(b"j/cursorpos").ok()?;
    let mut reply = String::new();
    connection.take(4096).read_to_string(&mut reply).ok()?;
    let coords: serde_json::Value = serde_json::from_str(&reply).ok()?;
    Some((
        i32::try_from(coords["x"].as_i64()?).ok()?,
        i32::try_from(coords["y"].as_i64()?).ok()?,
    ))
}

fn position(window: &gtk::ApplicationWindow, mode: &str, from_bar: bool) {
    let (monitor, center) = cursor_position()
        .and_then(|(x, y)| {
            let display = gdk::Display::default()?;
            let monitor = display
                .monitors()
                .iter::<gdk::Monitor>()
                .flatten()
                .find(|monitor| {
                    let area = monitor.geometry();
                    x >= area.x()
                        && x < area.x() + area.width()
                        && y >= area.y()
                        && y < area.y() + area.height()
                })?;
            let area = monitor.geometry();
            let center = (from_bar && y - area.y() <= 58).then_some(x - area.x());
            Some((monitor, center))
        })
        .map_or((None, None), |(monitor, center)| (Some(monitor), center));
    window.set_monitor(monitor.as_ref());
    window.set_anchor(Edge::Top, from_bar || mode != "session");
    window.set_anchor(Edge::Left, center.is_some());
    window.set_anchor(
        Edge::Right,
        center.is_none() && !matches!(mode, "calendar" | "music" | "session"),
    );
    if let (Some(monitor), Some(center), Some(panel)) = (monitor, center, window.child()) {
        let width = panel.measure(gtk::Orientation::Horizontal, -1).1;
        let max = (monitor.geometry().width() - width - SCREEN_MARGIN).max(SCREEN_MARGIN);
        window.set_margin(Edge::Left, (center - width / 2).clamp(SCREEN_MARGIN, max));
    }
}

fn build(app: &gtk::Application, mode: &str) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .resizable(false)
        .hide_on_close(true)
        .build();
    window.init_layer_shell();
    window.set_namespace(Some(&format!("native-rust-popup-{mode}")));
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, TOP_MARGIN);
    window.set_margin(Edge::Right, TOP_MARGIN);
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(window) = weak.upgrade() {
                window.set_visible(false);
            }
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
    ui::interactive_cursor(&window);
    let panel = ui::column();
    window.set_child(Some(&panel));
    match mode {
        "calendar" => calendar::build(&window, &panel),
        "volume" => volume::build(&window, &panel, false),
        "brightness" => brightness::build(&window, &panel),
        "microphone" => volume::build(&window, &panel, true),
        "music" => music::build(&window, &panel),
        "session" => session::build(&window, &panel),
        "bluetooth" => bluetooth::build(&window, &panel),
        "awake" => energy::awake(&window, &panel),
        "energy" => energy::build(&window, &panel),
        "wifi" => wifi::build(&window, &panel),
        _ => unreachable!("validated panel"),
    }
    window
}

fn toggle(app: &gtk::Application, panels: &Panels, mode: &str, from_bar: bool) {
    if !MODES.contains(&mode) {
        return;
    }
    let mut panels = panels.borrow_mut();
    if let Some(window) = panels.get(mode).filter(|window| window.is_visible()) {
        window.set_visible(false);
        return;
    }
    for window in panels.values() {
        window.set_visible(false);
    }
    let window = panels
        .entry(mode.to_owned())
        .or_insert_with(|| build(app, mode));
    position(window, mode, from_bar);
    window.set_visible(true);
}

fn config_root() -> PathBuf {
    std::env::var_os("HYPR_NATIVE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| glib::user_config_dir().join("hypr-native"))
}

fn main() -> glib::ExitCode {
    let panels = Panels::default();
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let hold = Rc::new(RefCell::new(None));
    let monitor = Rc::new(RefCell::new(None));
    let (running, styles) = (hold.clone(), monitor.clone());
    app.connect_startup(move |app| {
        *styles.borrow_mut() = ui::install_style(Path::new(&config_root()), &ui::theme_path());
        osd::build(app);
        *running.borrow_mut() = Some(app.hold());
    });
    let views = panels.clone();
    app.connect_command_line(move |app, command| {
        if let Some(mode) = command.arguments().get(1).and_then(|s| s.to_str()) {
            if !MODES.contains(&mode) {
                return glib::ExitCode::FAILURE;
            }
            toggle(app, &views, mode, false);
        }
        glib::ExitCode::SUCCESS
    });
    // The outside-click handler and the Waybar action can arrive in either order.
    let outside_dismiss = Rc::new(RefCell::new(None::<(String, std::time::Instant)>));
    let open = gio::SimpleAction::new("toggle", Some(glib::VariantTy::STRING));
    let weak = app.downgrade();
    let views = panels.clone();
    let recent_dismiss = outside_dismiss.clone();
    open.connect_activate(move |_, value| {
        if let (Some(app), Some(mode)) = (weak.upgrade(), value.and_then(glib::Variant::str)) {
            let dismissed_now = recent_dismiss
                .borrow()
                .as_ref()
                .is_some_and(|(name, time)| {
                    name == mode && time.elapsed() < Duration::from_millis(80)
                });
            if !dismissed_now {
                toggle(&app, &views, mode, true);
            }
        }
    });
    app.add_action(&open);
    let keyboard = gio::SimpleAction::new("toggle-keyboard", Some(glib::VariantTy::STRING));
    let weak = app.downgrade();
    let views = panels.clone();
    keyboard.connect_activate(move |_, value| {
        if let (Some(app), Some(mode)) = (weak.upgrade(), value.and_then(glib::Variant::str)) {
            toggle(&app, &views, mode, false);
        }
    });
    app.add_action(&keyboard);
    let dismiss = gio::SimpleAction::new("dismiss", Some(glib::VariantTy::STRING));
    let views = panels.clone();
    dismiss.connect_activate(move |_, value| {
        if let Some(mode) = value.and_then(glib::Variant::str)
            && let Some(window) = views
                .borrow()
                .get(mode)
                .filter(|window| window.is_visible())
        {
            *outside_dismiss.borrow_mut() = Some((mode.to_owned(), std::time::Instant::now()));
            window.set_visible(false);
        }
    });
    app.add_action(&dismiss);
    let quit = gio::SimpleAction::new("quit", None);
    let weak = app.downgrade();
    quit.connect_activate(move |_, _| {
        if let Some(app) = weak.upgrade() {
            app.quit();
        }
    });
    app.add_action(&quit);

    app.run()
}
