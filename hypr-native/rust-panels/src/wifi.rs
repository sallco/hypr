use crate::ui;
use futures_util::future::join_all;
use glib::variant::ObjectPath;
use gtk::{gio, glib, prelude::*};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

const NM: &str = "org.freedesktop.NetworkManager";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
type Settings = HashMap<String, HashMap<String, glib::Variant>>;

#[derive(Debug)]
struct Network {
    connected: bool,
    bssid: String,
    signal: u8,
    protected: bool,
    ssid: String,
}

fn parse_networks(text: &str) -> Vec<Network> {
    let mut seen = HashSet::new();
    text.lines()
        .filter_map(|line| {
            let mut parts = vec![String::new()];
            let mut escape = false;
            for c in line.chars() {
                if c == ':' && !escape {
                    parts.push(String::new());
                } else if c != '\\' || escape {
                    parts.last_mut()?.push(c);
                }
                escape = c == '\\' && !escape;
            }
            let [active, bssid, signal, security, ssid]: [String; 5] = parts.try_into().ok()?;
            let signal = signal.parse().ok()?;
            if ssid.is_empty() || !seen.insert(ssid.clone()) {
                return None;
            }
            Some(Network {
                connected: active == "*",
                bssid,
                signal,
                protected: !security.is_empty() && security != "--",
                ssid,
            })
        })
        .collect()
}

async fn nm_call(
    bus: &gio::DBusConnection,
    path: &str,
    interface: &str,
    method: &str,
    args: Option<&glib::Variant>,
) -> Option<glib::Variant> {
    bus.call_future(
        Some(NM),
        path,
        interface,
        method,
        args,
        None,
        gio::DBusCallFlags::NONE,
        1250,
    )
    .await
    .ok()
}

async fn saved_credentials(ssids: &HashSet<String>) -> HashSet<String> {
    if ssids.is_empty() {
        return HashSet::new();
    }
    let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
        return HashSet::new();
    };
    let Some((paths,)) = nm_call(
        &bus,
        "/org/freedesktop/NetworkManager/Settings",
        SETTINGS,
        "ListConnections",
        None,
    )
    .await
    .and_then(|value| value.get::<(Vec<ObjectPath>,)>()) else {
        return HashSet::new();
    };
    join_all(paths.iter().map(|path| {
        let bus = &bus;
        async move {
            let (profile,): (Settings,) = nm_call(bus, path, CONNECTION, "GetSettings", None)
                .await?
                .get()?;
            let bytes: Vec<u8> = profile.get("802-11-wireless")?.get("ssid")?.get()?;
            let ssid = String::from_utf8_lossy(&bytes).into_owned();
            if !ssids.contains(&ssid) || !profile.contains_key("802-11-wireless-security") {
                return None;
            }
            let (setting, keys): (&str, &[&str]) = if profile.contains_key("802-1x") {
                ("802-1x", &["password", "password-raw"])
            } else {
                (
                    "802-11-wireless-security",
                    &[
                        "psk",
                        "wep-key0",
                        "wep-key1",
                        "wep-key2",
                        "wep-key3",
                        "leap-password",
                    ],
                )
            };
            let args = (setting,).to_variant();
            let (secrets,): (Settings,) = nm_call(bus, path, CONNECTION, "GetSecrets", Some(&args))
                .await?
                .get()?;
            let fields = secrets.get(setting)?;
            let found = keys.iter().filter_map(|key| fields.get(*key)).any(|value| {
                value.str().is_some_and(|s| !s.is_empty())
                    || value.get::<Vec<u8>>().is_some_and(|v| !v.is_empty())
            });
            found.then_some(ssid)
        }
    }))
    .await
    .into_iter()
    .flatten()
    .collect()
}

struct Wifi {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    refresh: gtk::Button,
    radio: gtk::Button,
    rows: gtk::Box,
    status: gtk::Label,
    enabled: Cell<bool>,
    generation: Cell<u64>,
}

impl Wifi {
    fn set_status(&self, text: &str) {
        self.status.set_text(text);
        self.status.set_visible(!text.is_empty());
    }

    fn busy(&self, busy: bool) {
        for control in [&self.refresh, &self.radio] {
            control.set_sensitive(!busy);
        }
        self.rows.set_sensitive(!busy);
    }

    fn visible(&self, generation: u64) -> bool {
        self.generation.get() == generation
            && self.window.upgrade().is_some_and(|win| win.is_mapped())
    }

    fn load(self: &Rc<Self>, rescan: bool) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.busy(true);
        self.set_status("Buscando…");
        let wifi = self.clone();
        glib::spawn_future_local(async move {
            let state = ui::run("nmcli", &["radio", "wifi"]).await;
            if !wifi.visible(generation) {
                return;
            }
            let Some(state) = state else {
                wifi.clear();
                wifi.busy(false);
                wifi.radio.set_sensitive(false);
                wifi.set_status("Adaptador no disponible");
                return;
            };
            let enabled = state.trim() == "enabled";
            wifi.enabled.set(enabled);
            wifi.radio
                .set_label(if enabled { "Apagar" } else { "Encender" });
            if !enabled {
                wifi.clear();
                wifi.busy(false);
                wifi.set_status("Wi-Fi apagado");
                return;
            }
            let scan = if rescan { "yes" } else { "no" };
            let data = ui::run(
                "nmcli",
                &[
                    "-w",
                    "5",
                    "-t",
                    "-f",
                    "IN-USE,BSSID,SIGNAL,SECURITY,SSID",
                    "dev",
                    "wifi",
                    "list",
                    "--rescan",
                    scan,
                ],
            )
            .await;
            if !wifi.visible(generation) {
                return;
            }
            let Some(data) = data else {
                wifi.clear();
                wifi.busy(false);
                wifi.set_status("No se pudieron leer las redes");
                return;
            };
            let networks = parse_networks(&data);
            wifi.set_status(if networks.is_empty() {
                "No se encontraron redes"
            } else {
                ""
            });
            let lock_icons = wifi.render(networks);
            wifi.busy(false);

            // The list is already visible. Only the lock indicators wait for credentials.
            let ssids = lock_icons.iter().map(|(ssid, _)| ssid.clone()).collect();
            let saved = saved_credentials(&ssids).await;
            if wifi.visible(generation) {
                for (ssid, icon) in lock_icons {
                    if saved.contains(&ssid) {
                        icon.set_icon_name(Some("changes-allow-symbolic"));
                        icon.set_tooltip_text(Some("Red protegida · Credencial guardada"));
                    }
                }
            }
        });
    }

    fn clear(&self) {
        while let Some(row) = self.rows.first_child() {
            self.rows.remove(&row);
        }
    }

    fn render(self: &Rc<Self>, networks: Vec<Network>) -> Vec<(String, gtk::Image)> {
        self.clear();
        let mut lock_icons = Vec::new();
        for network in networks {
            let entry = gtk::Button::new();
            entry.set_widget_name(if network.connected {
                "selected"
            } else {
                "profile"
            });
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let name = gtk::Label::new(Some(&network.ssid));
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            name.set_max_width_chars(28);
            name.set_hexpand(true);
            name.set_xalign(0.0);
            row.append(&name);
            if network.protected {
                let icon = gtk::Image::from_icon_name("changes-prevent-symbolic");
                icon.set_tooltip_text(Some("Red protegida"));
                icon.set_pixel_size(14);
                row.append(&icon);
                lock_icons.push((network.ssid.clone(), icon));
            } else if network.connected {
                let icon = gtk::Image::from_icon_name("object-select-symbolic");
                icon.set_pixel_size(14);
                row.append(&icon);
            }
            let signal = gtk::Label::new(Some(&format!("{}%", network.signal)));
            signal.set_width_chars(4);
            signal.set_xalign(1.0);
            row.append(&signal);
            entry.set_child(Some(&row));
            self.rows.append(&entry);
            entry.set_sensitive(!network.connected);
            let wifi = Rc::downgrade(self);
            entry.connect_clicked(move |_| {
                if let Some(wifi) = wifi.upgrade() {
                    wifi.apply(
                        vec![
                            "-w".into(),
                            "20".into(),
                            "dev".into(),
                            "wifi".into(),
                            "connect".into(),
                            network.bssid.clone(),
                        ],
                        true,
                    );
                }
            });
        }
        lock_icons
    }

    fn apply(self: &Rc<Self>, args: Vec<String>, connect: bool) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.busy(true);
        self.set_status("Aplicando…");
        let wifi = self.clone();
        glib::spawn_future_local(async move {
            let refs: Vec<_> = args.iter().map(String::as_str).collect();
            let result =
                ui::run_with_timeout(if connect { "25" } else { "8" }, "nmcli", &refs).await;
            if !wifi.visible(generation) {
                return;
            }
            if result.is_some() {
                wifi.load(false);
            } else {
                wifi.busy(false);
                wifi.set_status(if connect {
                    "No se pudo conectar. Revisa el gestor de redes."
                } else {
                    "No se pudo completar la operación"
                });
            }
        });
    }
}

pub fn build(window: &gtk::ApplicationWindow, panel: &gtk::Box) {
    panel.set_width_request(350);
    let header = ui::header("Wi-Fi");
    let refresh = gtk::Button::with_label("Actualizar");
    let radio = gtk::Button::with_label("Apagar");
    header.append(&refresh);
    header.append(&radio);
    panel.append(&header);
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let list = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&rows)
        .build();
    list.add_css_class("network-list");
    panel.append(&list);
    let status = ui::label("", "chosen");
    status.set_wrap(true);
    status.set_max_width_chars(36);
    panel.append(&status);
    let advanced = gtk::Button::with_label("Abrir gestor de redes");
    panel.append(&advanced);
    let wifi = Rc::new(Wifi {
        window: window.downgrade(),
        refresh: refresh.clone(),
        radio: radio.clone(),
        rows,
        status,
        enabled: Cell::new(false),
        generation: Cell::new(0),
    });
    let state = Rc::downgrade(&wifi);
    refresh.connect_clicked(move |_| {
        if let Some(wifi) = state.upgrade() {
            wifi.load(true);
        }
    });
    let state = Rc::downgrade(&wifi);
    radio.connect_clicked(move |_| {
        if let Some(wifi) = state.upgrade() {
            let next = if wifi.enabled.get() { "off" } else { "on" };
            wifi.apply(["radio", "wifi", next].map(str::to_owned).to_vec(), false);
        }
    });
    let weak = window.downgrade();
    advanced.connect_clicked(move |_| {
        let argv =
            ["kitty", "--title", "Redes Wi-Fi", "nmtui", "connect"].map(std::ffi::OsStr::new);
        if gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE).is_ok()
            && let Some(window) = weak.upgrade()
        {
            window.set_visible(false);
        }
    });
    window.connect_map(move |_| wifi.load(false));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translates_escaped_names_and_drops_duplicates() {
        let rows = parse_networks(
            "*:AA\\:BB:70:WPA2:Café\\: invitados\n:CC:60:WPA2:Café\\: invitados\n:DD:40:--:Abierta",
        );
        assert_eq!(rows.len(), 2);
        assert!(rows[0].connected && rows[0].protected);
        assert_eq!(rows[0].bssid, "AA:BB");
        assert_eq!(rows[0].ssid, "Café: invitados");
        assert!(!rows[1].protected);
    }
}
