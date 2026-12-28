from gi.repository import Gio, GLib


def run(args, callback, seconds=8):
    try:
        proc = Gio.Subprocess.new(
            ['timeout', str(seconds), 'env', 'LC_ALL=C', *args],
            Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE)
    except GLib.Error as error:
        callback(False, '', str(error))
        return

    def done(job, result):
        try:
            _, output, errors = job.communicate_utf8_finish(result)
            callback(job.get_successful(), output or '', errors or '')
        except GLib.Error as error:
            callback(False, '', str(error))
    proc.communicate_utf8_async(None, None, done)


def watch_audio(objects, callback, cancellable):
    """Subscribe to changes in the requested PipeWire/PulseAudio objects."""
    listener = Gio.Subprocess.new(['env', 'LC_ALL=C', 'pactl', 'subscribe'],
                                  Gio.SubprocessFlags.STDOUT_PIPE)
    stream = Gio.DataInputStream.new(listener.get_stdout_pipe())

    def event(source, result):
        try:
            line, _ = source.read_line_finish_utf8(result)
        except GLib.Error:
            return
        if line is None:
            return
        if any(f' on {kind} ' in line for kind in objects):
            callback()
        source.read_line_async(0, cancellable, event)

    stream.read_line_async(0, cancellable, event)
    return listener
