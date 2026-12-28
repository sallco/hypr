#!/usr/bin/python
import gi, math, os, json, sys, subprocess, time
from pathlib import Path
gi.require_version('Gtk','3.0')
gi.require_version('GtkLayerShell','0.1')
from gi.repository import Gtk, Gdk, GdkPixbuf, GtkLayerShell as Layer, GLib, Gio, Pango

mode = sys.argv[1]
preview = '--preview' in sys.argv
state = Path(os.getenv('XDG_STATE_HOME') or Path.home()/'.local/state')/'hypr-native/theme'
app = Gtk.Application(application_id='local.hyprnative.'+mode+('Test' if preview else ''))
css = Gtk.CssProvider()

def style(*_):
    c = json.loads((state/'palette.json').read_text())
    shared = state/"panel-surface.css"
    controls = Path(__file__).resolve().parent.parent/"waybar/panel-controls.css"
    imports = f'@import url("{(state/"waybar.css").as_uri()}");\n@import url("{shared.as_uri()}");\n@import url("{controls.as_uri()}");\n'
    css.load_from_data((imports + '''
    @define-color panel_on_accent #%(onPrimary)s;
    @define-color panel_secondary #%(secondary)s;
    #panel switch:checked { background: @desktop_accent; }
    #panel switch:checked slider { background: @desktop_bg; }
    ''' % c).encode())

def button(parent, icon, title, callback, tile=False):
    b = Gtk.Button()
    b.get_accessible().set_name(title)
    b.set_tooltip_text(title)
    if tile:
        # Match the filled symbols already used in Waybar.
        b.set_name('tile')
        img = Gtk.Label(label=icon, name='session-icon',
                        valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        b.add(img)
    else:
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                      valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        img = Gtk.Image.new_from_icon_name(icon+'-symbolic', Gtk.IconSize.BUTTON)
        img.set_pixel_size(19)
        box.add(img)
        b.add(box)
    b.connect('clicked', lambda _: callback())
    parent.add(b)
    b.pic = img
    return b

def awake_panel(panel):
    idle = str(Path(__file__).with_name('idle'))
    def enabled():
        return json.loads(subprocess.check_output([idle, 'status']))['class'] == 'awake'

    panel.set_spacing(22)
    title = 'Mantener despierto'
    panel.add(Gtk.Label(label=title, name='month', xalign=0, hexpand=True))
    switch = Gtk.Switch(valign=Gtk.Align.CENTER, active=enabled())
    switch.get_accessible().set_name(title)
    switch.set_tooltip_text('Evita atenuar, bloquear, apagar la pantalla y suspender por inactividad.')
    panel.add(switch)

    def change(widget, _):
        active = widget.get_active()
        if active != enabled():
            if preview or subprocess.run([idle, 'on' if active else 'off']).returncode:
                widget.set_active(enabled())

    switch.connect('notify::active', change)

def power(win, panel, confirm=None):
    for child in panel.get_children():
        child.destroy()
    def run(cmd):
        if not preview:
            subprocess.Popen(cmd.split())
        win.destroy()
    if confirm:
        title, icon, cmd = confirm
        button(panel, '', 'Cancelar', lambda: power(win,panel), True).grab_focus()
        button(panel, icon, title, lambda: run(cmd), True)
    else:
        for title, icon, cmd in [
            ('Bloquear','','loginctl lock-session'),
            ('Suspender','','systemctl suspend'),
            ('Cerrar sesión','','uwsm stop'),
            ('Reiniciar','','systemctl reboot'),
            ('Apagar','','systemctl poweroff')]:
            def choose(t=title,i=icon,c=cmd):
                if t=='Bloquear': run(c)
                else: power(win,panel,(t,i,c))
            button(panel,icon,title,choose,True)
    panel.show_all()

def music(win, panel):
    gi.require_version('Playerctl','2.0')
    from gi.repository import Playerctl as P
    size = 228
    panel.set_spacing(28)
    cover = Gtk.Overlay(name='cover', valign=Gtk.Align.CENTER, no_show_all=True)
    panel.add(cover)
    canvas = Gtk.DrawingArea()
    canvas.set_size_request(size,size)
    canvas.show()
    cover.add(canvas)
    placeholder = Gtk.Image.new_from_icon_name('audio-x-generic-symbolic', Gtk.IconSize.DIALOG)
    placeholder.set_pixel_size(32)
    placeholder.set_halign(Gtk.Align.CENTER)
    placeholder.set_valign(Gtk.Align.CENTER)
    cover.add_overlay(placeholder)
    placeholder.show()
    artwork = None
    def draw_cover(_, cr):
        if artwork is None: return
        radius = 14
        for i, (x,y) in enumerate(((size-radius,radius),(size-radius,size-radius),
                                   (radius,size-radius),(radius,radius))):
            cr.arc(x,y,radius,(i-1)*math.pi/2,i*math.pi/2)
        cr.clip()
        Gdk.cairo_set_source_pixbuf(cr,artwork,(size-artwork.get_width())/2,
                                    (size-artwork.get_height())/2)
        cr.paint()
    canvas.connect('draw',draw_cover)
    right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, valign=Gtk.Align.CENTER)
    right.set_size_request(450,-1)
    panel.add(right)
    head = Gtk.Box(spacing=4)
    right.add(head)
    # Balance the close button only when the player is empty.
    spacer = Gtk.Box(no_show_all=True)
    head.add(spacer)
    info = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=7, hexpand=True)
    head.add(info)
    def line(name):
        text = Gtk.Label(name=name, xalign=0, ellipsize=Pango.EllipsizeMode.END,
                         max_width_chars=1, single_line_mode=True)
        info.add(text)
        return text
    title = line('title')
    artist = line('artist')
    artist.set_no_show_all(True)
    players = {}
    manager = P.PlayerManager()
    bus = Gio.bus_get_sync(Gio.BusType.SESSION,None)
    current = None
    art = None
    art_request = None
    length = 0
    pinned = None
    def cycle():
        nonlocal pinned
        names = list(players)
        if names:
            pinned = names[(names.index(current.props.player_instance)+1)%len(names)]
            update()
    switch = button(head,'object-flip-horizontal','Cambiar reproductor',cycle)
    close = button(head,'window-close','Cerrar',lambda:animate(win,False))
    balance = Gtk.SizeGroup(mode=Gtk.SizeGroupMode.HORIZONTAL)
    balance.add_widget(spacer)
    balance.add_widget(close)
    switch.set_no_show_all(True)
    for action in (switch,close): action.set_valign(Gtk.Align.CENTER)
    scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,0,1,0.001)
    scale.set_draw_value(False)
    scale.set_no_show_all(True)
    scale.get_accessible().set_name('Posición de reproducción')
    right.add(scale)
    def control(method, args=None):
        if not current: return
        name = 'org.mpris.MediaPlayer2.'+current.props.player_instance
        bus.call(name,'/org/mpris/MediaPlayer2','org.mpris.MediaPlayer2.Player',
                 method,args,None,Gio.DBusCallFlags.NO_AUTO_START,1500,None,None)
    seeking = 0
    def seek(_,kind,value):
        nonlocal seeking
        if current and length and current.props.can_seek:
            set_progress(value*length)
            if seeking: GLib.source_remove(seeking)
            target = current
            track = current.props.metadata.unpack().get('mpris:trackid')
            def commit():
                nonlocal seeking
                seeking = 0
                if target == current and track and track == current.props.metadata.unpack().get('mpris:trackid'):
                    control('SetPosition',GLib.Variant('(ox)',(track,int(length*scale.get_value()))))
                return False
            seeking = GLib.timeout_add(85,commit)
        return True
    scale.connect('change-value',seek)
    footer = Gtk.Box(name='transport', no_show_all=True)
    right.add(footer)
    elapsed = Gtk.Label(name='time', xalign=0, hexpand=True)
    duration = Gtk.Label(name='time', xalign=1, hexpand=True)
    footer.add(elapsed)
    row = Gtk.Box(spacing=14)
    footer.set_center_widget(row)
    footer.pack_end(duration,True,True,0)
    for child in (elapsed,duration,row): child.show()
    def timestamp(us):
        minutes, seconds = divmod(max(0,int(us//1_000_000)),60)
        hours, minutes = divmod(minutes,60)
        return f'{hours}:{minutes:02}:{seconds:02}' if hours else f'{minutes}:{seconds:02}'
    def set_progress(position):
        scale.set_value(position/length if length else 0)
        elapsed.set_text(timestamp(position) if length else '')
        duration.set_text(timestamp(length) if length else '')
    prev = button(row,'media-skip-backward','Anterior',lambda:control('Previous'))
    play = button(row,'media-playback-start','Reproducir o pausar',lambda:control('PlayPause'))
    play.set_name('play')
    nxt = button(row,'media-skip-forward','Siguiente',lambda:control('Next'))
    for action in (prev,play,nxt): action.pic.set_pixel_size(23)
    row.show_all()
    def load(url):
        nonlocal art, artwork, art_request
        if art_request:
            art_request.cancel()
        art = url
        artwork = None
        art_request = None
        placeholder.show()
        canvas.queue_draw()
        if not url.startswith(('https://','file:///')):
            return
        request = Gio.Cancellable()
        art_request = request

        def decoded(stream, result):
            nonlocal artwork
            try:
                pix = GdkPixbuf.Pixbuf.new_from_stream_finish(result)
                if request.is_cancelled():
                    return
                factor = size / min(pix.get_width(), pix.get_height())
                artwork = pix.scale_simple(round(pix.get_width()*factor),
                                           round(pix.get_height()*factor),GdkPixbuf.InterpType.BILINEAR)
                placeholder.hide()
                canvas.queue_draw()
            except GLib.Error:
                pass
            finally:
                stream.close_async(GLib.PRIORITY_DEFAULT, None, None)

        def opened(file, result):
            try:
                stream = file.read_finish(result)
                GdkPixbuf.Pixbuf.new_from_stream_at_scale_async(stream,size,size,True,request,decoded)
            except GLib.Error:
                pass

        Gio.File.new_for_uri(url).read_async(GLib.PRIORITY_DEFAULT,request,opened)
    def update():
        nonlocal current, length
        try:
            names = {n.instance:n for n in manager.props.player_names if n.name!='playerctld'}
            for k in list(players):
                if k not in names: del players[k]
            for k,n in names.items():
                if k not in players:
                    players[k]=P.Player.new_from_name(n)
                    for signal in ('metadata','playback-status','seeked'):
                        players[k].connect(signal,changed)
            def rank(p):
                return (p.props.playback_status==P.PlaybackStatus.PLAYING, bool(p.get_title()),p==current,p.props.player_name=='spotify')
            current = players.get(pinned) or max(players.values(),key=rank,default=None)
            p = current
            cover.set_visible(p is not None)
            right.set_size_request(520 if p else 450, -1)
            title.set_name("track-title" if p else "title")
            spacer.set_visible(p is None)
            info.set_valign(Gtk.Align.CENTER if p is None else Gtk.Align.FILL)
            title.set_xalign(0.5 if p is None else 0)
            switch.set_visible(len(players)>1)
            if p: switch.set_tooltip_text(f'Cambiar reproductor · {p.props.player_name}')
            song = (p.get_title() or 'Sin título') if p else 'Sin reproducción'
            by = (p.get_artist() or p.get_album() or '') if p else ''
            for widget, value in ((title,song),(artist,by)):
                widget.set_text(value or " ")
                widget.set_tooltip_text(value or None)
                widget.set_visible(widget is title or p is not None)
            data = p.props.metadata.unpack() if p and p.props.metadata is not None else {}
            url = data.get('mpris:artUrl','')
            if art!=url: load(url)
            length = max(0,data.get('mpris:length',0))
            footer.set_visible(bool(p))
            scale.set_visible(p is not None)
            scale.set_sensitive(bool(p and length and p.props.can_seek))
            if not seeking: set_progress(p.props.position if length else 0)
            playing = p and p.props.playback_status==P.PlaybackStatus.PLAYING
            play.pic.set_from_icon_name('media-playback-'+('pause' if playing else 'start')+'-symbolic',Gtk.IconSize.BUTTON)
            play.set_sensitive(bool(p and (p.props.can_pause if playing else p.props.can_play)))
            prev.set_sensitive(bool(p and p.props.can_go_previous))
            nxt.set_sensitive(bool(p and p.props.can_go_next))
        except GLib.Error:
            players.clear()
        return True
    queued = False
    def changed(*_):
        nonlocal queued
        def refresh():
            nonlocal queued
            queued = False
            update()
            return False
        if not queued:
            queued = True
            GLib.idle_add(refresh)
    manager.connect('name-appeared',changed)
    manager.connect('name-vanished',changed)
    update()
    def progress():
        if not win.get_visible(): return False
        if current and length>0 and not seeking:
            try:
                set_progress(current.props.position)
            except GLib.Error: changed()
        return True
    def show(*_):
        changed()
        win.timer = GLib.timeout_add(250,progress)
    win.connect('show',show)
    win.connect('hide',lambda *_:GLib.source_remove(win.timer))

def animate(win, opening):
    if getattr(win,'tick',0):
        win.remove_tick_callback(win.tick)
    win.opening = opening
    initial = getattr(win,'fraction',0.0)
    distance = 34
    duration = (230000 if opening else 165000)*abs(int(opening)-initial)
    def paint(value):
        win.fraction = value
        Layer.set_margin(win,Layer.Edge.TOP,round(9-distance*(1-value)))
        Gtk.Widget.set_opacity(win,value)
    if opening and not win.get_visible():
        paint(0)
        win.show_all()
    start = None
    def frame(_,clock):
        nonlocal start
        now = clock.get_frame_time()
        if start is None: start=now
        t=min(1,(now-start)/max(duration,1))
        easing = 1-(1-t)**3 if opening else t*t
        paint(initial+(int(opening)-initial)*easing)
        if t<1: return True
        win.tick=0
        if not opening:
            if mode=='music': win.hide()
            else: win.destroy()
        return False
    win.tick=win.add_tick_callback(frame)

def anchor_to_button(win):
    try:
        position = json.loads(subprocess.check_output(['hyprctl','-j','cursorpos'],timeout=0.3))
    except (ValueError, OSError, subprocess.SubprocessError):
        return False
    display = win.get_display()
    monitor = display.get_monitor_at_point(position['x'],position['y'])
    if monitor is None:
        return False
    geometry = monitor.get_geometry()
    if not 0 <= position['y']-geometry.y <= 58:
        return False
    Layer.set_monitor(win,monitor)
    Layer.set_anchor(win,Layer.Edge.TOP,True)
    Layer.set_anchor(win,Layer.Edge.RIGHT,False)
    Layer.set_anchor(win,Layer.Edge.LEFT,True)
    center = position['x']-geometry.x

    def place(widget, allocation=None):
        width = allocation.width if allocation else widget.get_preferred_width()[1]
        left = max(8,min(geometry.width-width-8,round(center-width/2)))
        if Layer.get_margin(win,Layer.Edge.LEFT) != left:
            Layer.set_margin(win,Layer.Edge.LEFT,left)

    panel = win.get_child()
    panel.show_all()
    if getattr(win,'anchor_handler',0):
        panel.disconnect(win.anchor_handler)
    win.anchor_handler = panel.connect('size-allocate',place)
    place(panel)
    return True


def activate(app, from_bar=False):
    if app.get_windows():
        win=app.get_windows()[0]
        if from_bar and getattr(win,'dismissed_outside',False) and getattr(win,'tick',0):
            return
        win.dismissed_outside = False
        if mode=='session' and not getattr(win,'opening',False):
            win.destroy()
        else:
            opening = not getattr(win,'opening',False)
            if opening:
                if from_bar:
                    anchor_to_button(win)
                elif mode=='music':
                    if getattr(win,'anchor_handler',0):
                        win.get_child().disconnect(win.anchor_handler)
                        win.anchor_handler = 0
                    Layer.set_anchor(win,Layer.Edge.LEFT,False)
            animate(win,opening)
        return
    win=Gtk.ApplicationWindow(application=app)
    win.set_visual(win.get_screen().get_rgba_visual())
    Layer.init_for_window(win)
    Layer.set_namespace(win,'native-popup-'+mode)
    Layer.set_layer(win,Layer.Layer.OVERLAY)
    Layer.set_keyboard_mode(win,Layer.KeyboardMode.ON_DEMAND)
    win.connect('key-press-event',lambda w,e:(animate(w,False) if mode!="session" else w.destroy()) if e.keyval==Gdk.KEY_Escape else False)
    style()
    Gtk.StyleContext.add_provider_for_screen(win.get_screen(),css,800)
    win.monitor=Gio.File.new_for_path(str(state)).monitor_directory(Gio.FileMonitorFlags.NONE,None)
    win.monitor.connect('changed',lambda _,f,*args:style() if f.get_basename()=='palette.json' and f.query_exists(None) else None)
    panel=Gtk.Box(spacing=24) if mode=='music' else Gtk.Box(spacing=9)
    panel.set_name('panel')
    win.set_resizable(False)
    win.add(panel)
    if mode=='music':
        Layer.set_anchor(win,Layer.Edge.TOP,True)
        music(win,panel)

    elif mode in ('energy','wifi','bluetooth','volume','microphone','awake'):
        Layer.set_anchor(win,Layer.Edge.TOP,True)
        Layer.set_anchor(win,Layer.Edge.RIGHT,True)
        Layer.set_margin(win,Layer.Edge.RIGHT,9)
        if mode == 'awake':
            awake_panel(panel)
        elif mode == 'energy':
            import energy
            energy.build(panel)
        elif mode=='volume':
            import volume
            volume.build(panel,button)
        elif mode=='microphone':
            import microphone
            microphone.build(panel,button)
        else:
            import connectivity
            connectivity.build(panel,mode)
    elif mode=='calendar':
        import month_view
        Layer.set_anchor(win,Layer.Edge.TOP,True)
        month_view.build(panel,button)
    else:
        power(win,panel)
    if '--warm' not in sys.argv:
        anchored = (from_bar or '--bar' in sys.argv) and anchor_to_button(win)
        if mode=='session' and not anchored:
            win.show_all()
        else:
            animate(win,True)
    if preview: GLib.timeout_add(3600,win.destroy)

bar_action = Gio.SimpleAction.new('from-bar',None)
bar_action.connect('activate',lambda *_:activate(app,True))
app.add_action(bar_action)

def dismiss(*_):
    win = next(iter(app.get_windows()),None)
    if not win or not win.get_visible():
        return
    if mode == 'session' and not getattr(win,'opening',False):
        if not getattr(win,'tick',0):
            win.destroy()
        return
    if not getattr(win,'opening',False):
        return
    win.dismissed_outside = True
    animate(win,False)

dismiss_action = Gio.SimpleAction.new('dismiss',None)
dismiss_action.connect('activate',dismiss)
app.add_action(dismiss_action)
app.connect('activate',activate)
sys.exit(app.run([sys.argv[0]]))
