use gtk::{gio, glib, prelude::*};
use std::{ffi::OsStr, path::Path};

pub fn column() -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 9);
    panel.set_widget_name("panel");
    panel
}

pub fn header(title: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&label(title, "month"));
    row
}

pub fn label(title: &str, name: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(title));
    label.set_widget_name(name);
    label.set_xalign(0.0);
    label.set_hexpand(true);
    label
}

pub fn level_slider(minimum: f64) -> gtk::Scale {
    let slider = gtk::Scale::with_range(gtk::Orientation::Vertical, minimum, 100.0, 1.0);
    slider.add_css_class("level-rail");
    slider.set_inverted(true);
    slider.set_halign(gtk::Align::Center);
    slider.set_draw_value(false);
    slider
}

pub fn icon(name: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(name);
    button.set_tooltip_text(Some(tooltip));
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    button
}

pub fn interactive_cursor(window: &gtk::ApplicationWindow) {
    let motion = gtk::EventControllerMotion::new();
    motion.set_propagation_phase(gtk::PropagationPhase::Capture);
    let update = |controller: &gtk::EventControllerMotion, x, y| {
        let Some(root) = controller.widget() else { return };
        let mut target = root.pick(x, y, gtk::PickFlags::INSENSITIVE);
        let mut interactive = false;
        while let Some(widget) = target {
            if widget.is::<gtk::Button>() || widget.is::<gtk::Switch>() || widget.is::<gtk::Range>() {
                interactive = widget.is_sensitive();
                break;
            }
            target = widget.parent();
        }
        if interactive != root.cursor().is_some() {
            root.set_cursor_from_name(interactive.then_some("pointer"));
        }
    };
    motion.connect_enter(update);
    motion.connect_motion(update);
    motion.connect_leave(|controller| {
        if let Some(root) = controller.widget() {
            root.set_cursor(None);
        }
    });
    window.add_controller(motion);
}

pub async fn run(program: &str, args: &[&str]) -> Option<String> {
    run_with_timeout("8", program, args).await
}

pub async fn run_with_timeout(seconds: &str, program: &str, args: &[&str]) -> Option<String> {
    let argv: Vec<_> = ["timeout", seconds, "env", "LC_ALL=C", program]
        .into_iter()
        .chain(args.iter().copied())
        .map(OsStr::new)
        .collect();
    let job = gio::Subprocess::newv(
        &argv,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    )
    .ok()?;
    let (stdout, _) = job.communicate_utf8_future(None).await.ok()?;
    job.is_successful()
        .then(|| stdout.unwrap_or_default().to_string())
}

pub fn install_style(root: &Path, theme: &Path) -> Option<gio::FileMonitor> {
    let provider = gtk::CssProvider::new();
    let display = gtk::gdk::Display::default()?;
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER,
    );
    let root = root.to_owned();
    let theme = theme.to_owned();
    let monitor = gio::File::for_path(&theme)
        .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        .ok();
    let refresh = move || {
        let Ok(data) = std::fs::read(theme.join("palette.json")) else {
            return;
        };
        let Ok(colors) = serde_json::from_slice::<std::collections::HashMap<String, String>>(&data)
        else {
            return;
        };
        let (Some(on_accent), Some(secondary)) = (colors.get("onPrimary"), colors.get("secondary"))
        else {
            return;
        };
        if [on_accent, secondary]
            .iter()
            .any(|c| c.len() != 6 || !c.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return;
        }
        let imports = [
            theme.join("waybar.css"),
            theme.join("panel-surface.css"),
            root.join("waybar/panel-controls.css"),
        ]
        .iter()
        .map(|path| format!("@import url(\"{}\");\n", gio::File::for_path(path).uri()))
        .collect::<String>();
        provider.load_from_data(&format!("{imports}@define-color panel_on_accent #{on_accent};\n@define-color panel_secondary #{secondary};"));
    };
    refresh();
    if let Some(monitor) = &monitor {
        let refresh = std::rc::Rc::new(refresh);
        let pending = std::rc::Rc::new(std::cell::RefCell::new(None::<glib::SourceId>));
        monitor.connect_changed(move |_, file, other, _| {
            let affects_style = [Some(file), other].into_iter().flatten().any(|file| {
                matches!(
                    file.basename().as_deref().and_then(Path::to_str),
                    Some("palette.json" | "waybar.css" | "panel-surface.css")
                )
            });
            if affects_style {
                if let Some(source) = pending.take() {
                    source.remove();
                }
                let refresh = refresh.clone();
                let scheduled = pending.clone();
                let source = glib::timeout_add_local_once(
                    std::time::Duration::from_millis(60),
                    move || {
                        scheduled.take();
                        refresh();
                    },
                );
                *pending.borrow_mut() = Some(source);
            }
        });
    }
    monitor
}

pub fn theme_path() -> std::path::PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| glib::home_dir().join(".local/state"));
    state.join("hypr-native/theme")
}

pub fn launch(args: &[&str]) -> bool {
    let argv: Vec<_> = args.iter().map(OsStr::new).collect();
    gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE).is_ok()
}

pub fn audio_subscription() -> Option<(gio::Subprocess, gio::DataInputStream)> {
    let argv = ["env", "LC_ALL=C", "pactl", "subscribe"].map(OsStr::new);
    let job = gio::Subprocess::newv(
        &argv,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    )
    .ok()?;
    let stream = gio::DataInputStream::new(&job.stdout_pipe()?);
    Some((job, stream))
}
