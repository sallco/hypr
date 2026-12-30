"""Render the shared, read-only volume and brightness indicators for Waybar."""
import json
from pathlib import Path
import sys
from tempfile import NamedTemporaryFile


def write_atomic(path, content):
    with NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as staged:
        staged.write(content)
    Path(staged.name).replace(path)


source, destination = map(Path, sys.argv[1:])
config = json.loads((source / "config").read_text())
modules = json.loads((source / "modules.jsonc").read_text())
states = {f"level-{level}": level for level in range(101)}
modules["pulseaudio#volume"]["states"] = states

# GTK CSS cannot use the module's numeric value inside a gradient.
# Use plain paths so Waybar's file watcher also tracks the imported stylesheets.
theme = destination.parent / "theme"
styles = [theme / "waybar.css", theme / "waybar-fonts.css", source / "style.css"]
rules = [f'@import url("{path.resolve()}");' for path in styles]
for level in range(101):
    rules.append(
        f"#pulseaudio.volume:not(.muted).level-{level}, #custom-brightness.level-{level} "
        "{ background-image: linear-gradient(to top, "
        f"@desktop_accent {level}%, @level_track {level}%); }}"
    )

destination.mkdir(parents=True, exist_ok=True)
write_atomic(destination / "config.json", json.dumps({**config, **modules}, ensure_ascii=False))
write_atomic(destination / "style.css", "\n".join(rules) + "\n")
