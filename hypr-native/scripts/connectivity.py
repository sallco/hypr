from gi.repository import Pango
import shutil
import subprocess

from gi.repository import GLib, Gtk


from panel_process import run


def build(panel, mode):
    panel.set_orientation(Gtk.Orientation.VERTICAL)
    panel.set_size_request(350, -1)
    heading = Gtk.Box(spacing=6)
    panel.add(heading)
    heading.add(Gtk.Label(label='Wi-Fi' if mode == 'wifi' else 'Bluetooth',
                          name='month', xalign=0, hexpand=True))
    refresh = Gtk.Button(label='Actualizar')
    heading.add(refresh)
    radio = Gtk.Button()
    heading.add(radio)
    scroll = Gtk.ScrolledWindow(max_content_height=325, propagate_natural_height=True)
    scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
    panel.add(scroll)
    rows = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
    scroll.add(rows)
    status = Gtk.Label(name='chosen', xalign=0, wrap=True, max_width_chars=36)
    panel.add(status)
    advanced = Gtk.Button(label='Abrir gestor de redes' if mode == 'wifi' else 'Abrir gestor Bluetooth')
    panel.add(advanced)
    open_panel = True
    panel.connect('destroy', lambda *_: close())
    enabled = False

    def close():
        nonlocal open_panel
        open_panel = False

    def launch():
        if mode == 'wifi':
            # nmtui can prompt interactively for credentials through NetworkManager.
            args = ['kitty', '--title', 'Redes Wi-Fi', 'nmtui', 'connect']
        else:
            args = [shutil.which('overskride') or 'blueman-manager']
        subprocess.Popen(args)
        panel.get_toplevel().destroy()

    def clear():
        for child in rows.get_children():
            child.destroy()

    def add_row(text, detail, command=None, selected=False, indicators=()):
        row = Gtk.Box(spacing=12)
        name = Gtk.Label(label=text, xalign=0, hexpand=True)
        name.set_ellipsize(Pango.EllipsizeMode.END)
        name.set_max_width_chars(28)
        row.add(name)
        for icon_name, description in indicators:
            icon = Gtk.Image.new_from_icon_name(icon_name, Gtk.IconSize.MENU)
            icon.set_pixel_size(14)
            icon.set_valign(Gtk.Align.CENTER)
            icon.set_tooltip_text(description)
            row.add(icon)
        row.add(Gtk.Label(label=detail, xalign=1, width_chars=4 if mode == 'wifi' else -1))
        button = Gtk.Button(name='selected' if selected else 'profile')
        button.add(row)
        if indicators:
            button.get_accessible().set_description(" · ".join(description for _, description in indicators))
        if command:
            button.connect('clicked', lambda *_: command())
        else:
            button.set_sensitive(False)
        rows.add(button)
        button.show_all()

    def busy(value):
        for widget in (rows, refresh, radio):
            widget.set_sensitive(not value)

    def apply(args, fallback=False):
        busy(True)
        status.set_text('Aplicando…')

        def finished(ok, _output, _error):
            if not open_panel:
                return
            if not ok:
                busy(False)
                status.set_text('La conexión requiere más datos. Abre el gestor de redes.'
                                if fallback else 'No se pudo completar la operación')
                return
            load()
        run(args, finished, seconds=25)

    def load(rescan=False):
        busy(True)
        status.set_text('Buscando…')
        args = ['nmcli', 'radio', 'wifi'] if mode == 'wifi' else ['bluetoothctl', 'show']

        def state(ok, output, _error):
            nonlocal enabled
            if not open_panel:
                return
            clear()
            if not ok:
                status.set_text('Adaptador no disponible')
                refresh.set_sensitive(True)
                return
            enabled = output.strip() == 'enabled' if mode == 'wifi' else 'Powered: yes' in output
            radio.set_label('Apagar' if enabled else 'Encender')
            if not enabled:
                status.set_text('Wi-Fi apagado' if mode == 'wifi' else 'Bluetooth apagado')
                busy(False)
                return
            if mode == 'wifi':
                wifi_scan(rescan)
            else:
                run(['bluetoothctl', 'devices', 'Connected'],
                    lambda ok, data, err: connected(ok, data))
        run(args, state)

    def wifi_scan(rescan):
        import gi
        gi.require_version('NM', '1.0')
        from gi.repository import NM

        def scan(saved):
            run(['nmcli', '-w', '5', '-t', '-f', 'IN-USE,BSSID,SIGNAL,SECURITY,SSID',
                 'dev', 'wifi', 'list', '--rescan', 'yes' if rescan else 'no'],
                lambda ok, output, error: wifi_rows(ok, output, error, saved))

        def profiles_ready(_source, result, _data):
            if not open_panel:
                return
            try:
                client = NM.Client.new_finish(result)
            except GLib.Error:
                scan(set())
                return

            requests = []
            for profile in client.get_connections():
                wifi = profile.get_setting_wireless()
                if not (wifi and profile.get_setting_wireless_security() and wifi.get_ssid()):
                    continue
                ssid = wifi.get_ssid().get_data().decode('utf-8', 'replace')
                setting = '802-1x' if profile.get_setting_802_1x() else '802-11-wireless-security'
                requests.append((profile, ssid, setting))

            saved = set()
            pending = len(requests)
            if not pending:
                scan(saved)
                return

            def secret_ready(profile, secret_result, context):
                nonlocal pending
                ssid, setting = context
                try:
                    # GetSecrets reads stored credentials without attempting a connection.
                    # Keep only the result of the presence check.
                    section = profile.get_secrets_finish(secret_result).unpack().get(setting, {})
                    keys = ('password', 'password-raw') if setting == '802-1x' else (
                        'psk', 'wep-key0', 'wep-key1', 'wep-key2', 'wep-key3', 'leap-password')
                    if any(section.get(key) for key in keys):
                        saved.add(ssid)
                except GLib.Error:
                    pass
                pending -= 1
                if not pending and open_panel:
                    scan(saved)

            for profile, ssid, setting in requests:
                profile.get_secrets_async(setting, None, secret_ready, (ssid, setting))

        NM.Client.new_async(None, profiles_ready, None)

    def wifi_rows(ok, output, _error, saved):
        if not open_panel:
            return
        seen = set()
        for line in output.splitlines():
            # nmcli escapes delimiters and literal backslashes in terse output.
            fields, field, quoted = [], '', False
            for char in line:
                if quoted:
                    field += char
                    quoted = False
                elif char == '\\':
                    quoted = True
                elif char == ':':
                    fields.append(field)
                    field = ''
                else:
                    field += char
            fields.append(field)
            if len(fields) != 5:
                continue
            active, bssid, signal, security, ssid = fields
            if not ssid or ssid in seen:
                continue
            seen.add(ssid)
            selected = active == '*'
            indicators = []
            if security and security != '--':
                if ssid in saved:
                    indicators.append(('changes-allow-symbolic', 'Red protegida · Credencial guardada'))
                else:
                    indicators.append(('changes-prevent-symbolic', 'Red protegida'))
            elif selected:
                indicators.append(('object-select-symbolic', 'Conectada'))
            add_row(ssid, signal + '%', None if selected else lambda ap=bssid: apply(
                ['nmcli', '-w', '20', 'dev', 'wifi', 'connect', ap], fallback=True), selected,
                indicators=indicators)
        status.set_text('' if seen else 'No se encontraron redes' if ok else 'No se pudieron leer las redes')
        busy(False)

    def addresses(output):
        return {line.split(maxsplit=2)[1]: line.split(maxsplit=2)[2]
                for line in output.splitlines() if line.startswith('Device ') and len(line.split(maxsplit=2)) == 3}

    def connected(ok, output):
        active = addresses(output) if ok else {}

        def paired(ok, data, _error):
            if not open_panel:
                return
            devices = addresses(data) | active
            for address, name in devices.items():
                selected = address in active
                add_row(name, 'Conectado' if selected else 'Vinculado',
                        lambda addr=address, connected=selected: apply(
                            ['bluetoothctl', 'disconnect' if connected else 'connect', addr]), selected)
            status.set_text('' if devices else 'Abre el gestor para emparejar un dispositivo'
                            if ok else 'No se pudieron leer los dispositivos')
            busy(False)
        run(['bluetoothctl', 'devices', 'Paired'], paired)

    def toggle():
        if mode == 'wifi':
            apply(['nmcli', 'radio', 'wifi', 'off' if enabled else 'on'])
        else:
            apply(['bluetoothctl', 'power', 'off' if enabled else 'on'])

    refresh.connect('clicked', lambda *_: load(rescan=True))
    radio.connect('clicked', lambda *_: toggle())
    advanced.connect('clicked', lambda *_: launch())
    load()
