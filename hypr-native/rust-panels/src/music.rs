use crate::ui;
use glib::variant::ObjectPath;
use gtk::{gdk, gdk_pixbuf, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

const OBJECT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
type Properties = HashMap<String, glib::Variant>;

#[derive(Clone, Debug)]
struct Track {
    player: String,
    track_id: Option<ObjectPath>,
    title: String,
    artist: String,
    artwork: String,
    duration: i64,
    position: i64,
    playing: bool,
    seek: bool,
    play_pause: bool,
    next: bool,
    previous: bool,
}

impl Track {
    fn parse(player: &str, properties: Properties) -> Self {
        let string = |key: &str| {
            properties
                .get(key)
                .and_then(glib::Variant::str)
                .unwrap_or_default()
        };
        let flag = |key: &str| {
            properties
                .get(key)
                .and_then(glib::Variant::get)
                .unwrap_or(false)
        };
        let metadata: Properties = properties
            .get("Metadata")
            .and_then(glib::Variant::get)
            .unwrap_or_default();
        let text = |key: &str| {
            metadata
                .get(key)
                .and_then(glib::Variant::str)
                .unwrap_or_default()
        };
        let playing = string("PlaybackStatus") == "Playing";
        Self {
            player: player.into(),
            track_id: metadata.get("mpris:trackid").and_then(|id| {
                id.get::<ObjectPath>()
                    .or_else(|| ObjectPath::try_from(id.str()?).ok())
            }),
            title: text("xesam:title").into(),
            artist: metadata
                .get("xesam:artist")
                .and_then(glib::Variant::get::<Vec<String>>)
                .filter(|names| !names.is_empty())
                .map(|names| names.join(", "))
                .unwrap_or_else(|| text("xesam:album").into()),
            artwork: text("mpris:artUrl").into(),
            duration: metadata
                .get("mpris:length")
                .and_then(|length| {
                    length.get::<i64>().or_else(|| {
                        i64::try_from(length.get::<u64>()?).ok()
                    })
                })
                .unwrap_or_default()
                .max(0),
            position: properties
                .get("Position")
                .and_then(glib::Variant::get)
                .unwrap_or_default(),
            playing,
            seek: flag("CanSeek"),
            play_pause: if playing {
                flag("CanPause")
            } else {
                flag("CanPlay")
            },
            next: flag("CanGoNext"),
            previous: flag("CanGoPrevious"),
        }
    }
}

fn timestamp(microseconds: i64) -> String {
    let sec = microseconds.max(0) / 1_000_000;
    if sec >= 3600 {
        format!("{}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
    } else {
        format!("{}:{:02}", sec / 60, sec % 60)
    }
}

struct Music {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    bus: RefCell<Option<gio::DBusConnection>>,
    timer: RefCell<Option<glib::SourceId>>,
    pending_seek: RefCell<Option<glib::SourceId>>,
    refreshing: Cell<bool>,
    updating: Cell<bool>,
    track: RefCell<Option<Track>>,
    pinned: RefCell<Option<String>>,
    players: RefCell<Vec<String>>,
    art_url: RefCell<String>,
    art_job: RefCell<Option<glib::JoinHandle<()>>>,
    picture: gtk::Picture,
    placeholder: gtk::Label,
    title: gtk::Label,
    artist: gtk::Label,
    switch: gtk::Button,
    scale: gtk::Scale,
    elapsed: gtk::Label,
    duration: gtk::Label,
    play: gtk::Button,
    play_symbol: gtk::Stack,
    next: gtk::Button,
    previous: gtk::Button,
}

impl Music {
    fn visible(&self) -> bool {
        self.window
            .upgrade()
            .is_some_and(|window| window.is_mapped())
    }

    fn refresh(self: &Rc<Self>) {
        if !self.visible() || self.refreshing.replace(true) {
            return;
        }
        let state = self.clone();
        glib::spawn_future_local(async move {
            let current_bus = state.bus.borrow().clone();
            let bus = match current_bus {
                Some(bus) => Some(bus),
                None => gio::bus_get_future(gio::BusType::Session).await.ok(),
            };
            let mut tracks = Vec::new();
            if let Some(bus) = bus {
                *state.bus.borrow_mut() = Some(bus.clone());
                let names = bus
                    .call_future(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        "org.freedesktop.DBus",
                        "ListNames",
                        None,
                        None,
                        gio::DBusCallFlags::NONE,
                        700,
                    )
                    .await
                    .ok()
                    .and_then(|r| r.get::<(Vec<String>,)>())
                    .map(|p| p.0)
                    .unwrap_or_default();
                tracks = futures_util::future::join_all(
                    names
                        .iter()
                        .filter(|name| {
                            name.starts_with("org.mpris.MediaPlayer2.")
                                && !name.ends_with(".playerctld")
                        })
                        .map(|name| {
                            let bus = &bus;
                            async move {
                                let args = (PLAYER,).to_variant();
                                let reply = bus
                                    .call_future(
                                        Some(name),
                                        OBJECT,
                                        "org.freedesktop.DBus.Properties",
                                        "GetAll",
                                        Some(&args),
                                        None,
                                        gio::DBusCallFlags::NO_AUTO_START,
                                        700,
                                    )
                                    .await
                                    .ok()?;
                                Some(Track::parse(name, reply.get::<(Properties,)>()?.0))
                            }
                        }),
                )
                .await
                .into_iter()
                .flatten()
                .collect();
            }
            state.refreshing.set(false);
            if !state.visible() {
                return;
            }
            tracks.sort_by(|a, b| a.player.cmp(&b.player));
            *state.players.borrow_mut() = tracks.iter().map(|t| t.player.clone()).collect();
            let pinned = state.pinned.borrow().clone();
            let last = state.track.borrow().as_ref().map(|t| t.player.clone());
            let next = tracks.into_iter().max_by_key(|t| {
                (
                    pinned.as_ref() == Some(&t.player),
                    t.playing,
                    !t.title.is_empty(),
                    last.as_ref() == Some(&t.player),
                    t.player.ends_with(".spotify"),
                )
            });
            state.render(next);
        });
    }

    fn render(self: &Rc<Self>, track: Option<Track>) {
        if self.pending_seek.borrow().is_some()
            && self
                .track
                .borrow()
                .as_ref()
                .and_then(|v| v.track_id.as_ref())
                != track.as_ref().and_then(|v| v.track_id.as_ref())
            && let Some(timer) = self.pending_seek.take()
        {
            timer.remove();
        }
        self.switch.set_visible(self.players.borrow().len() > 1);
        if let Some(track) = &track {
            let title = if track.title.is_empty() {
                "Sin título"
            } else {
                &track.title
            };
            self.title.set_text(title);
            self.title.set_tooltip_text(Some(title));
            self.artist.set_text(if track.artist.is_empty() {
                " "
            } else {
                &track.artist
            });
            self.artist.set_tooltip_text(Some(&track.artist));
            self.scale
                .set_sensitive(track.seek && track.duration > 0 && track.track_id.is_some());
            self.play_symbol
                .set_visible_child_name(if track.playing { "pause" } else { "play" });
            self.play.set_sensitive(track.play_pause);
            self.next.set_sensitive(track.next);
            self.previous.set_sensitive(track.previous);
            self.duration.set_text(&if track.duration > 0 {
                timestamp(track.duration)
            } else {
                String::new()
            });
            if self.pending_seek.borrow().is_none() {
                self.updating.set(true);
                self.scale.set_value(if track.duration > 0 {
                    track.position as f64 / track.duration as f64
                } else {
                    0.0
                });
                self.updating.set(false);
                self.elapsed.set_text(&if track.duration > 0 {
                    timestamp(track.position)
                } else {
                    String::new()
                });
            }
            self.load_art(&track.artwork);
        } else {
            self.title.set_text("Sin reproducción");
            self.title.set_tooltip_text(None);
            self.artist.set_text(" ");
            self.artist.set_tooltip_text(None);
            self.elapsed.set_text("—:—");
            self.duration.set_text("—:—");
            self.updating.set(true);
            self.scale.set_value(0.0);
            self.updating.set(false);
            self.scale.set_sensitive(false);
            for button in [&self.play, &self.next, &self.previous] {
                button.set_sensitive(false);
            }
            self.load_art("");
        }
        *self.track.borrow_mut() = track;
    }

    fn load_art(self: &Rc<Self>, url: &str) {
        if *self.art_url.borrow() == url {
            return;
        }
        *self.art_url.borrow_mut() = url.to_owned();
        if let Some(job) = self.art_job.take() {
            job.abort();
        }
        self.picture.set_paintable(None::<&gdk::Texture>);
        self.placeholder.set_visible(true);
        if !url.starts_with("https://") && !url.starts_with("file:///") {
            return;
        }
        let file = gio::File::for_uri(url);
        let state = Rc::downgrade(self);
        *self.art_job.borrow_mut() = Some(glib::spawn_future_local(async move {
            let Ok(stream) = file.read_future(glib::Priority::DEFAULT).await else {
                return;
            };
            let pixbuf =
                gdk_pixbuf::Pixbuf::from_stream_at_scale_future(&stream, 456, 456, true).await;
            let _ = stream.close_future(glib::Priority::DEFAULT).await;
            if let (Some(state), Ok(pixbuf)) = (state.upgrade(), pixbuf) {
                state
                    .picture
                    .set_paintable(Some(&gdk::Texture::for_pixbuf(&pixbuf)));
                state.placeholder.set_visible(false);
            }
        }));
    }

    fn control(self: &Rc<Self>, method: &'static str, args: Option<glib::Variant>) {
        let (Some(bus), Some(track)) = (self.bus.borrow().clone(), self.track.borrow().clone())
        else {
            return;
        };
        let state = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let _ = bus
                .call_future(
                    Some(&track.player),
                    OBJECT,
                    PLAYER,
                    method,
                    args.as_ref(),
                    None,
                    gio::DBusCallFlags::NO_AUTO_START,
                    1200,
                )
                .await;
            if let Some(state) = state.upgrade() {
                state.refresh();
            }
        });
    }
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.set_orientation(gtk::Orientation::Horizontal);
    panel.set_spacing(28);
    let cover = gtk::Overlay::builder()
        .valign(gtk::Align::Center)
        .overflow(gtk::Overflow::Hidden)
        .build();
    cover.set_widget_name("cover");
    let picture = gtk::Picture::builder()
        .can_shrink(true)
        .hexpand(true)
        .vexpand(true)
        .content_fit(gtk::ContentFit::Cover)
        .build();
    let placeholder = gtk::Label::builder()
        .label("")
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    placeholder.add_css_class("music-placeholder");
    // Only the themed slot participates in layout, regardless of texture dimensions.
    cover.set_child(Some(&gtk::Box::default()));
    cover.add_overlay(&picture);
    cover.add_overlay(&placeholder);
    panel.append(&cover);
    let right = gtk::Box::new(gtk::Orientation::Vertical, 12);
    right.add_css_class("music-details");
    right.set_valign(gtk::Align::Center);
    panel.append(&right);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    right.append(&head);
    let info = gtk::Box::new(gtk::Orientation::Vertical, 7);
    info.set_hexpand(true);
    head.append(&info);
    let title = ui::label("Sin reproducción", "track-title");
    let artist = ui::label("", "artist");
    for label in [&title, &artist] {
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(1);
        label.set_single_line_mode(true);
        info.append(label);
    }
    let switch = ui::icon("object-flip-horizontal-symbolic", "Cambiar reproductor");
    head.append(&switch);
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.001);
    scale.set_draw_value(false);
    scale.update_property(&[gtk::accessible::Property::Label("Posición de reproducción")]);
    right.append(&scale);
    let footer = gtk::CenterBox::new();
    footer.set_widget_name("transport");
    let elapsed = ui::label("", "time");
    let duration = ui::label("", "time");
    duration.set_xalign(1.0);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    let previous = ui::icon("media-skip-backward-symbolic", "Anterior");
    let play = gtk::Button::new();
    play.set_widget_name("play");
    play.set_tooltip_text(Some("Reproducir o pausar"));
    play.update_property(&[gtk::accessible::Property::Label("Reproducir o pausar")]);
    let play_symbol = gtk::Stack::new();
    play_symbol.set_halign(gtk::Align::Center);
    play_symbol.set_valign(gtk::Align::Center);
    let triangle = gtk::DrawingArea::builder()
        .content_width(23)
        .content_height(23)
        .build();
    triangle.set_draw_func(|widget, context, width, height| {
        let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        let scale = f64::from(width.min(height)) / 19.0;
        let color = widget.color();
        context.set_source_rgba(
            f64::from(color.red()),
            f64::from(color.green()),
            f64::from(color.blue()),
            f64::from(color.alpha()),
        );
        context.translate(x, y);
        context.scale(scale, scale);
        context.move_to(-7.0, -3.8);
        context.curve_to(-7.0, -6.0, -5.4, -7.0, -3.4, -6.0);
        context.line_to(4.6, -2.0);
        // The tip reaches x = 7 at the midpoint of this curve.
        context.curve_to(7.8, -0.4, 7.8, 0.4, 4.6, 2.0);
        context.line_to(-3.4, 6.0);
        context.curve_to(-5.4, 7.0, -7.0, 6.0, -7.0, 3.8);
        context.close_path();
        let _ = context.fill();
    });
    play_symbol.add_named(&triangle, Some("play"));
    let pause = gtk::Image::from_icon_name("media-playback-pause-symbolic");
    pause.set_pixel_size(23);
    play_symbol.add_named(&pause, Some("pause"));
    play.set_child(Some(&play_symbol));
    let next = ui::icon("media-skip-forward-symbolic", "Siguiente");
    for button in [&previous, &next] {
        if let Some(image) = button.child().and_downcast::<gtk::Image>() {
            image.set_pixel_size(23);
        }
    }
    for button in [&previous, &play, &next] {
        controls.append(button);
    }
    footer.set_start_widget(Some(&elapsed));
    footer.set_center_widget(Some(&controls));
    footer.set_end_widget(Some(&duration));
    right.append(&footer);

    let state = Rc::new(Music {
        window: window.downgrade(),
        bus: Default::default(),
        timer: Default::default(),
        pending_seek: Default::default(),
        refreshing: Cell::new(false),
        updating: Cell::new(false),
        track: Default::default(),
        pinned: Default::default(),
        players: Default::default(),
        art_url: Default::default(),
        art_job: Default::default(),
        picture,
        placeholder,
        title,
        artist,
        switch: switch.clone(),
        scale: scale.clone(),
        elapsed,
        duration,
        play: play.clone(),
        play_symbol,
        next: next.clone(),
        previous: previous.clone(),
    });
    state.render(None);
    for (btn, method) in [(previous, "Previous"), (play, "PlayPause"), (next, "Next")] {
        let weak = Rc::downgrade(&state);
        btn.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                state.control(method, None);
            }
        });
    }
    let weak = Rc::downgrade(&state);
    switch.connect_clicked(move |_| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        if let Some(track) = state.track.borrow().as_ref() {
            let players = state.players.borrow();
            if let Some(index) = players.iter().position(|name| *name == track.player) {
                *state.pinned.borrow_mut() = Some(players[(index + 1) % players.len()].clone());
            }
        }
        state.refresh();
    });
    let weak = Rc::downgrade(&state);
    scale.connect_value_changed(move |scale| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        if state.updating.get() {
            return;
        }
        let Some(track) = state.track.borrow().clone() else {
            return;
        };
        let Some(id) = track.track_id else {
            return;
        };
        let position = (scale.value() * track.duration as f64).round() as i64;
        state.elapsed.set_text(&timestamp(position));
        if let Some(timer) = state.pending_seek.take() {
            timer.remove();
        }
        let weak = Rc::downgrade(&state);
        *state.pending_seek.borrow_mut() = Some(glib::timeout_add_local_once(
            Duration::from_millis(85),
            move || {
                if let Some(state) = weak.upgrade() {
                    state.pending_seek.take();
                    if state.track.borrow().as_ref().is_some_and(|current| {
                        current.track_id.as_ref() == Some(&id) && current.player == track.player
                    }) {
                        state.control("SetPosition", Some((id, position).to_variant()));
                    }
                }
            },
        ));
    });
    let close_state = state.clone();
    window.connect_unmap(move |_| {
        if let Some(timer) = close_state.timer.take() {
            timer.remove();
        }
    });
    window.connect_map(move |_| {
        state.refresh();
        let weak = Rc::downgrade(&state);
        *state.timer.borrow_mut() = Some(glib::timeout_add_local(
            Duration::from_millis(350),
            move || {
                if let Some(state) = weak.upgrade() {
                    state.refresh();
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            },
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_spotify_timing_and_text_track_id() {
        let id = "/com/spotify/track/example";
        let metadata = Properties::from([
            ("mpris:trackid".into(), id.to_variant()),
            ("mpris:length".into(), 213_401_000u64.to_variant()),
        ]);
        let track = Track::parse(
            "org.mpris.MediaPlayer2.spotify",
            Properties::from([
                ("Metadata".into(), metadata.to_variant()),
                ("Position".into(), 146_896_000i64.to_variant()),
                ("CanSeek".into(), true.to_variant()),
            ]),
        );
        assert_eq!(track.track_id, ObjectPath::try_from(id).ok());
        assert_eq!(timestamp(track.duration), "3:33");
        assert_eq!(timestamp(track.position), "2:26");
        assert!(track.seek);
    }
}
