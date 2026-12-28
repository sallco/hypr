#!/usr/bin/python
import os, subprocess, gi
from pathlib import Path
import time
gi.require_version('Gtk','3.0')
gi.require_version('GtkLayerShell','0.1')
from gi.repository import Gtk, Gdk, GtkLayerShell as Layer, Gio, GLib

theme=Path(os.getenv('XDG_STATE_HOME') or Path.home()/'.local/state')/'hypr-native/theme'
surface=theme/'panel-surface.css'
app=Gtk.Application(application_id='local.hyprnative.osd')

def start(app):
    if app.get_windows(): return
    win=Gtk.ApplicationWindow(application=app)
    win.set_visual(win.get_screen().get_rgba_visual())
    Layer.init_for_window(win)
    Layer.set_namespace(win,'native-osd')
    Layer.set_layer(win,Layer.Layer.OVERLAY)
    Layer.set_keyboard_mode(win,Layer.KeyboardMode.NONE)
    Layer.set_anchor(win,Layer.Edge.BOTTOM,True)
    Layer.set_margin(win,Layer.Edge.BOTTOM,86)
    win.set_resizable(False)
    css=Gtk.CssProvider()
    def style(*_):
        imports=f'@import url("{(theme/"waybar.css").as_uri()}");\n@import url("{surface.as_uri()}");\n'
        css.load_from_data((imports+"""
        window {background:transparent;}
        #pill {padding:14px 19px;}
        #pill label {font-size:13px;font-weight:500;}
        image {color:@desktop_accent;}
        trough,progress {min-height:6px;border:none;border-radius:4px;}
        trough {background:alpha(@desktop_fg,0.17);}
        progress {background:@desktop_accent;}
        """).encode())
    style()
    Gtk.StyleContext.add_provider_for_screen(win.get_screen(),css,800)
    win.monitor=Gio.File.new_for_path(str(theme)).monitor_directory(Gio.FileMonitorFlags.NONE,None)
    win.monitor.connect('changed',lambda _,f,*a:style() if f.get_basename()=='waybar.css' and f.query_exists(None) else None)
    box=Gtk.Box(name='pill',spacing=13)
    icon=Gtk.Image(pixel_size=20)
    title=Gtk.Label()
    bar=Gtk.ProgressBar(valign=Gtk.Align.CENTER)
    bar.set_size_request(164,-1)
    amount=Gtk.Label(width_chars=4,xalign=1)
    for child in (icon,title,bar,amount): box.add(child)
    win.add(box)
    timer=0
    def dismiss():
        nonlocal timer
        timer=0
        win.hide()
        return False
    def display(label,symbol,n):
        nonlocal timer
        if timer: GLib.source_remove(timer)
        icon.set_from_icon_name(symbol+'-symbolic',Gtk.IconSize.BUTTON)
        title.set_text(label)
        bar.set_fraction(min(1,max(0,n/100)))
        amount.set_text(f'{n}%')
        if not win.get_visible(): win.show_all()
        timer=GLib.timeout_add(1250,dismiss)
    screen=next(Path('/sys/class/backlight').glob('*/actual_brightness'),None)
    if screen:
        maximum=int(screen.with_name('max_brightness').read_text())
        win.brightness=screen.open('rb',buffering=0)
        light_timer=0
        def show_light():
            nonlocal light_timer
            light_timer=0
            value=int(screen.with_name('brightness').read_text())
            display('Brillo','display-brightness',round(100*value/maximum))
            return False
        def light(*args):
            nonlocal light_timer
            win.brightness.seek(0)
            win.brightness.read()
            if args and not light_timer:
                light_timer=GLib.timeout_add(35,show_light)
            return True
        light()
        GLib.io_add_watch(win.brightness,GLib.IO_PRI,light)
    pending=0
    last=None
    def volume():
        nonlocal last,pending
        pending=0
        try:
            result=subprocess.check_output(['wpctl','get-volume','@DEFAULT_AUDIO_SINK@'],text=True,timeout=.4,env=dict(os.environ,LC_ALL='C'))
            n=round(float(result.split()[1])*100)
        except (ValueError,IndexError,subprocess.SubprocessError): return False
        muted='MUTED' in result
        try:
            from_panel = time.time() - (Path(GLib.get_user_runtime_dir())/'hypr-native-volume-slider').stat().st_mtime < 0.65
        except FileNotFoundError:
            from_panel = False
        if last is not None and last!=(n,muted) and not from_panel:
            level='muted' if muted or n==0 else 'low' if n<34 else 'medium' if n<67 else 'high'
            display('Silencio' if muted else 'Volumen','audio-volume-'+level,0 if muted else n)
        last=(n,muted)
        return False
    def subscribe():
        volume()
        proc=Gio.Subprocess.new(['/usr/bin/env','LC_ALL=C','pactl','subscribe'],Gio.SubprocessFlags.STDOUT_PIPE)
        stream=Gio.DataInputStream.new(proc.get_stdout_pipe())
        def event(source,res):
            nonlocal pending
            try: line=source.read_line_finish_utf8(res)[0]
            except GLib.Error: line=None
            if line is None:
                GLib.timeout_add_seconds(3,subscribe)
                return
            if (' on sink ' in line or ' on server ' in line) and not pending:
                pending=GLib.timeout_add(24,volume)
            source.read_line_async(0,None,event)
        stream.read_line_async(0,None,event)
        win.proc=proc
        return False
    subscribe()

app.connect('activate',start)
app.run([])
