import json

from gi.repository import Gio, GLib, Gtk, Pango

from panel_process import run, watch_audio


def input_choices(sources):
    """Expose physical ports as choices even when they share one source."""
    for source in sources:
        name = source['name']
        if (source.get('monitor_of_sink') is not None or name.endswith('.monitor')
                or source.get('properties', {}).get('device.class') == 'monitor'):
            continue
        ports = source.get('ports', [])
        for port in ports:
            if port.get('availability') != 'not available' or port['name'] == source.get('active_port'):
                yield (name, port['name'], port.get('description') or source['description'])
        if not ports:
            yield (name, None, source['description'])


def build(panel, button):
    panel.set_orientation(Gtk.Orientation.VERTICAL)
    panel.set_size_request(350, -1)
    header = Gtk.Box(spacing=6)
    panel.add(header)
    header.add(Gtk.Label(label='Micrófono', name='month', xalign=0, hexpand=True))
    level = Gtk.Label(name='chosen')
    header.add(level)

    controls = Gtk.Box(spacing=8)
    panel.add(controls)
    mute = button(controls, 'microphone-sensitivity-medium', 'Silenciar o activar micrófono',
                  lambda: change([['set-source-mute', active[0], 'toggle']]) if active else None)
    slider = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
    slider.set_hexpand(True)
    slider.set_draw_value(False)
    slider.get_accessible().set_name('Nivel de entrada del micrófono')
    controls.add(slider)

    def open_mixer():
        try:
            Gio.Subprocess.new(['pwvucontrol', '--tab=3'], Gio.SubprocessFlags.NONE)
        except GLib.Error:
            set_status('No se pudo abrir PWvucontrol')
        else:
            panel.get_toplevel().destroy()

    button(controls, 'preferences-system', 'Abrir dispositivos de entrada en PWvucontrol', open_mixer)
    mute.set_sensitive(False)
    slider.set_sensitive(False)
    scroll = Gtk.ScrolledWindow(max_content_height=220, propagate_natural_height=True)
    scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
    panel.add(scroll)
    rows = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
    scroll.add(rows)
    status = Gtk.Label(name='chosen', xalign=0, wrap=True, max_width_chars=36, no_show_all=True)
    panel.add(status)
    def set_status(message):
        status.set_text(message)
        status.set_visible(bool(message))

    set_status('Buscando entradas…')

    active = None
    previous_rows = None
    updating = False
    reading = False
    changing = False
    refresh_id = 0
    slider_id = 0
    cancellation = Gio.Cancellable()
    listener = None

    def schedule_refresh():
        nonlocal refresh_id
        if not refresh_id and not cancellation.is_cancelled():
            refresh_id = GLib.timeout_add(90, refresh)

    def refresh():
        nonlocal reading, refresh_id
        refresh_id = 0
        if cancellation.is_cancelled():
            return GLib.SOURCE_REMOVE
        if reading or changing or slider_id:
            schedule_refresh()
            return GLib.SOURCE_REMOVE
        reading = True

        def got_sources(ok, output, _error):
            nonlocal reading
            reading = False
            if cancellation.is_cancelled() or changing or slider_id:
                return
            if not ok:
                show_state(None, [], 'No se pudieron leer las entradas')
                return
            try:
                sources = json.loads(output)
            except json.JSONDecodeError:
                show_state(None, [], 'No se pudieron leer las entradas')
                return
            current = next((source for source in sources if source['name'] == default), None)
            options = list(input_choices(sources))
            show_state(current, options, '' if options else 'No hay entradas disponibles')

        def got_default(ok, output, _error):
            nonlocal default, reading
            if cancellation.is_cancelled():
                reading = False
                return
            default = output.strip() if ok else ''
            run(['pactl', '-f', 'json', 'list', 'sources'], got_sources)

        default = ''
        run(['pactl', 'get-default-source'], got_default)
        return GLib.SOURCE_REMOVE

    def show_state(current, options, message):
        nonlocal active, updating, previous_rows
        active = (current['name'], current.get('active_port')) if current else None
        slider.set_sensitive(current is not None)
        mute.set_sensitive(current is not None)
        muted = bool(current and current.get('mute'))
        mute.pic.set_from_icon_name(
            f'microphone-sensitivity-{"muted" if muted else "medium"}-symbolic', Gtk.IconSize.BUTTON)
        values = [int(channel['value_percent'].rstrip('%'))
                  for channel in current.get('volume', {}).values()] if current else []
        value = round(sum(values)/len(values)) if values else 0
        level.set_text(f'{value}%' if current else '')
        updating = True
        slider.set_value(min(value, 100))
        updating = False
        set_status(message)
        signature = (active, tuple(options))
        if previous_rows == signature:
            return
        previous_rows = signature
        for row in rows.get_children():
            row.destroy()
        for source, port, title in options:
            selected = (source, port) == active
            entry = Gtk.Button(name='selected' if selected else 'profile')
            row = Gtk.Box(spacing=8)
            label = Gtk.Label(label=title, xalign=0, hexpand=True, ellipsize=Pango.EllipsizeMode.END)
            row.add(label)
            if selected:
                row.add(Gtk.Image.new_from_icon_name('object-select-symbolic', Gtk.IconSize.MENU))
            entry.add(row)
            entry.set_tooltip_text(title)
            entry.connect('clicked', lambda _, name=source, route=port: select(name, route))
            rows.add(entry)
            entry.show_all()

    def change(commands):
        nonlocal changing
        if changing or cancellation.is_cancelled():
            return
        changing = True
        rows.set_sensitive(False)

        def next_command(ok=True, _output='', _error=''):
            nonlocal changing
            if cancellation.is_cancelled():
                return
            if ok and commands:
                run(['pactl', *commands.pop(0)], next_command)
                return
            changing = False
            rows.set_sensitive(True)
            if ok:
                schedule_refresh()
            else:
                set_status('No se pudo cambiar el micrófono')

        next_command()

    def select(source, port):
        commands = []
        if port and (source, port) != active:
            commands.append(['set-source-port', source, port])
        if not active or source != active[0]:
            commands.append(['set-default-source', source])
        if commands:
            change(commands)

    def slider_changed(scale):
        nonlocal slider_id
        if updating or not active:
            return
        source, value = active[0], round(scale.get_value())
        level.set_text(f'{value}%')
        if slider_id:
            GLib.source_remove(slider_id)

        def apply_volume():
            nonlocal slider_id
            if changing:
                return GLib.SOURCE_CONTINUE
            slider_id = 0
            change([['set-source-volume', source, f'{value}%']])
            return GLib.SOURCE_REMOVE

        slider_id = GLib.timeout_add(60, apply_volume)

    def close(*_):
        cancellation.cancel()
        for timer in (refresh_id, slider_id):
            if timer:
                GLib.source_remove(timer)
        if listener:
            listener.force_exit()

    slider.connect('value-changed', slider_changed)
    panel.connect('destroy', close)
    try:
        listener = watch_audio(('source', 'card', 'server'), schedule_refresh, cancellation)
    except GLib.Error:
        pass
    schedule_refresh()
