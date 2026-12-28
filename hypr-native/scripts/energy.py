from pathlib import Path
from gi.repository import Gtk, Gio, GLib

service = 'org.freedesktop.UPower.PowerProfiles'
path = '/org/freedesktop/UPower/PowerProfiles'
choices = [('power-saver','Ahorro','power-profile-power-saver'),
           ('balanced','Equilibrado','power-profile-balanced'),
           ('performance','Rendimiento','power-profile-performance')]

def build(panel):
    panel.set_orientation(Gtk.Orientation.VERTICAL)
    panel.set_size_request(310,-1)
    head = Gtk.Box()
    panel.add(head)
    head.add(Gtk.Label(label='Energía',name='month',hexpand=True,xalign=0))
    battery = next(Path('/sys/class/power_supply').glob('BAT*'),None)
    if battery and (battery/'capacity').exists():
        head.add(Gtk.Label(label=(battery/'capacity').read_text().strip()+'%',name='artist'))
    status = Gtk.Label(name='chosen',xalign=0)
    try:
        proxy=Gio.DBusProxy.new_for_bus_sync(Gio.BusType.SYSTEM,Gio.DBusProxyFlags.NONE,
                                              None,service,path,service,None)
        available={p['Profile'] for p in proxy.get_cached_property('Profiles').unpack()}
    except (GLib.Error,AttributeError):
        panel.add(Gtk.Label(label='Servicio de energía no disponible'))
        return
    buttons={}
    def refresh(*args):
        active=proxy.get_cached_property('ActiveProfile').unpack()
        for key,(btn,mark) in buttons.items():
            btn.set_name('selected' if key==active else 'profile')
            mark.set_opacity(1 if key==active else 0)
        reason=proxy.get_cached_property('PerformanceDegraded')
        status.set_text('Rendimiento limitado por el sistema' if reason and reason.unpack() else 'Perfil de energía del sistema')
    def applied(obj,res):
        panel.set_sensitive(True)
        try:
            obj.call_finish(res)
            refresh()
        except GLib.Error:
            status.set_text('No se pudo cambiar el perfil')
    def choose(_,key):
        if key==proxy.get_cached_property('ActiveProfile').unpack(): return
        panel.set_sensitive(False)
        proxy.call('org.freedesktop.DBus.Properties.Set',GLib.Variant('(ssv)',(service,'ActiveProfile',GLib.Variant('s',key))),
                   Gio.DBusCallFlags.NONE,4000,None,applied)
    for key,name,icon in choices:
        if key not in available: continue
        b=Gtk.Button()
        row=Gtk.Box(spacing=12,margin_start=6,margin_end=6)
        row.add(Gtk.Image.new_from_icon_name(icon+'-symbolic',Gtk.IconSize.BUTTON))
        row.add(Gtk.Label(label=name,xalign=0,hexpand=True))
        mark=Gtk.Image.new_from_icon_name('object-select-symbolic',Gtk.IconSize.BUTTON)
        row.add(mark)
        b.add(row)
        panel.add(b)
        buttons[key]=(b,mark)
        b.connect('clicked',choose,key)
    panel.add(status)
    proxy.connect('g-properties-changed',refresh)
    refresh()
