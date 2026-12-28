from pathlib import Path

from gi.repository import Gio, GLib, Gtk

from panel_process import watch_audio

SINK = '@DEFAULT_AUDIO_SINK@'


def build(panel, button):
    panel.set_orientation(Gtk.Orientation.VERTICAL)
    panel.set_size_request(315, -1)
    header = Gtk.Box(spacing=6)
    panel.add(header)
    header.add(Gtk.Label(label='Volumen', name='month', xalign=0, hexpand=True))
    level = Gtk.Label(name='chosen')
    header.add(level)
    row = Gtk.Box(spacing=8)
    panel.add(row)
    mute = button(row, 'audio-volume-medium', 'Silenciar o activar sonido', lambda: set_audio('set-mute', 'toggle'))
    slider = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
    slider.set_draw_value(False)
    slider.set_hexpand(True)
    slider.set_sensitive(False)
    row.add(slider)
    button(row, 'preferences-system', 'Configuración de audio', open_mixer)
    pending = 0
    reading = False
    updating = False
    last_request = None
    listener = None
    cancellable = Gio.Cancellable()
    marker = Path(GLib.get_user_runtime_dir())/'hypr-native-volume-slider'

    def refresh():
        nonlocal reading
        if reading or pending or last_request is not None or cancellable.is_cancelled():
            return
        reading = True
        job = Gio.Subprocess.new(['wpctl', 'get-volume', SINK],
                                 Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE)

        def done(proc, result):
            nonlocal reading, updating
            reading = False
            try:
                _, output, _ = proc.communicate_utf8_finish(result)
                value = round(float(output.split()[1])*100)
            except (GLib.Error, IndexError, ValueError):
                return
            muted = '[MUTED]' in output
            level.set_text(f'{value}%')
            icon = 'muted' if muted or value == 0 else 'low' if value < 34 else 'medium' if value < 67 else 'high'
            mute.pic.set_from_icon_name(f'audio-volume-{icon}-symbolic', Gtk.IconSize.BUTTON)
            slider.set_sensitive(True)
            if not pending and last_request is None:
                updating = True
                slider.set_value(value)
                updating = False
        job.communicate_utf8_async(None, cancellable, done)

    def set_audio(operation, argument):
        nonlocal last_request
        marker.touch(mode=0o600)
        job = Gio.Subprocess.new(['wpctl', operation, SINK, argument], Gio.SubprocessFlags.STDERR_SILENCE)
        last_request = job

        def done(proc, result):
            nonlocal last_request
            try:
                proc.wait_finish(result)
            except GLib.Error:
                return
            if last_request == proc:
                last_request = None
                refresh()
        job.wait_async(cancellable, done)

    def changed(scale):
        nonlocal pending
        if updating:
            return
        value = round(scale.get_value())
        level.set_text(f'{value}%')
        if pending:
            GLib.source_remove(pending)

        def apply():
            nonlocal pending
            pending = 0
            set_audio('set-volume', f'{value}%')
            return GLib.SOURCE_REMOVE
        pending = GLib.timeout_add(40, apply)

    def close(*_):
        cancellable.cancel()
        if pending:
            GLib.source_remove(pending)
        if listener:
            listener.force_exit()

    slider.connect('value-changed', changed)
    panel.connect('destroy', close)
    refresh()
    listener = watch_audio(('sink', 'server'), refresh, cancellable)


def open_mixer():
    Gio.Subprocess.new(['pavucontrol'], Gio.SubprocessFlags.NONE)
