"""Render shared settings in the formats each desktop component reads."""
import json
import re
import subprocess
import tomllib


def substitute(template, values):
    return re.sub(r"{{\s*(?:\$)?(\w+)(?:\.hex)?\s*}}",
                  lambda match: str(values[match[1]]), template)


def read_theme(root):
    return tomllib.loads((root / "theme.toml").read_text())


def render_styles(root, destination, colors, theme):
    fonts = theme["fonts"]
    glass = theme["glass"]
    panel_fonts = {
        key: json.dumps(fonts[key], ensure_ascii=False)
        for key in ("music_title", "music_time", "music_artist")
    }
    panel_fonts["panel_font"] = json.dumps(fonts["panels"], ensure_ascii=False)
    panel = substitute((root / "templates/panel-surface.css").read_text(),
                       {**glass, **panel_fonts})
    (destination / "panel-surface.css").write_text(panel)

    waybar = json.dumps(fonts["waybar"], ensure_ascii=False)
    symbols = json.dumps(fonts["waybar_symbols"], ensure_ascii=False)
    (destination / "waybar-fonts.css").write_text(
        f"* {{ font-family: {waybar}, monospace; }}\n"
        f"#keyboard-state label.numlock {{ font-family: {symbols}, sans-serif; }}\n"
    )
    rofi = json.dumps(fonts["rofi"], ensure_ascii=False)
    (destination / "rofi-fonts.rasi").write_text(f"* {{ font: {rofi}; }}\n")
    (destination / "kitty-fonts.conf").write_text(
        f"font_family {fonts['kitty_family']}\nfont_size {fonts['kitty_size']}\n"
    )
    fuzzel = substitute((root / "templates/fuzzel.ini").read_text(),
                        {**colors, "fuzzel_font": fonts["fuzzel"]})
    (destination / "fuzzel.ini").write_text(fuzzel)

    roles = {
        "accent": "primary", "lock_bg": "surface", "lock_text": "onSurface",
        "lock_muted": "onSurfaceVariant", "lock_error": "error",
    }
    lines = [f"${name} = rgb({colors[role]})" for name, role in roles.items()]
    lines.extend([
        f"$panel_font = {fonts['panels']}",
        f"$lock_icon_font = {fonts['lock_symbols']}",
        f"$panel_radius = {glass['radius']}",
    ])
    for token, role, setting in (
        ("panel_surface", "surface", "surface_opacity"),
        ("panel_border", "primary", "border_opacity"),
    ):
        alpha = round(theme["lock_field"][setting] * 255)
        lines.append(f"${token} = rgba({colors[role]}{alpha:02x})")
    (destination / "lock-colors.conf").write_text("\n".join(lines) + "\n")


def update_app_fonts(config, fonts):
    for version in ("gtk-3.0", "gtk-4.0"):
        path = config / version / "settings.ini"
        if path.exists():
            previous = path.read_text()
            updated = re.sub(r"(?m)^gtk-font-name=.*$",
                             lambda _: f"gtk-font-name={fonts['gtk']}", previous)
            if updated != previous:
                path.write_text(updated)
    subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "font-name",
                    fonts["gtk"].replace(",", "", 1)], check=True)
    path = config / "kdeglobals"
    if path.exists():
        previous = path.read_text()
        updated = re.sub(r"(?m)^font=[^,]*,[^,]*,",
                         lambda _: f"font={fonts['kde_family']},{fonts['kde_size']},", previous)
        if updated != previous:
            path.write_text(updated)


if __name__ == "__main__":
    import fcntl
    import sys
    from pathlib import Path
    from tempfile import TemporaryDirectory

    root = Path(__file__).resolve().parents[1]
    state, config = map(Path, sys.argv[1:])
    destination = state / "theme"
    with (state / "wallpaper.lock").open("a") as lock, TemporaryDirectory(dir=state) as tmp:
        fcntl.flock(lock, fcntl.LOCK_EX)
        colors_file = destination / "palette.json"
        colors = json.loads(colors_file.read_text())
        theme = read_theme(root)
        staged = Path(tmp)
        render_styles(root, staged, colors, theme)
        update_app_fonts(config, theme["fonts"])
        for artifact in staged.iterdir():
            artifact.replace(destination / artifact.name)
        # Trigger reloads in already-running GTK panels and the OSD.
        colors_file.touch()
        (destination / "waybar.css").touch()
