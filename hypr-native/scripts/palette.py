import json
from PIL import Image
from tempfile import TemporaryDirectory
import re
import sys
from pathlib import Path

from theme import read_theme, render_styles

from materialyoucolor.dynamiccolor.material_dynamic_colors import MaterialDynamicColors
from materialyoucolor.hct import Hct
from materialyoucolor.quantize import ImageQuantizeCelebi
from materialyoucolor.scheme.scheme_tonal_spot import SchemeTonalSpot


def palette(image):
    with TemporaryDirectory() as tmp, Image.open(image) as original:
        small = str(Path(tmp) / "sample.png")
        original.thumbnail((360, 360))
        original.convert("RGB").save(small)
        counts = ImageQuantizeCelebi(small, 1, 64)
    seeds = [(Hct.from_int(argb), count) for argb, count in counts.items()]
    total = sum(n for _, n in seeds)
    # Group adjacent hues so that a large shaded area counts as a single family.
    def weight(c):
        return sum(n for other,n in seeds if abs((other.hue-c.hue+180)%360-180)<16)
    bases = [(c,n) for c,n in seeds if c.chroma>7 and n>=total*.005]
    base = max(bases or seeds, key=lambda pair: weight(pair[0]) + pair[1])[0]
    accents = [(c,n) for c,n in bases if 20<c.tone<92 and c.chroma>18]
    seed = max(accents, key=lambda pair: weight(pair[0])**.4 * pair[0].chroma, default=(base,0))[0]
    scheme = SchemeTonalSpot(seed, True, 0)
    result = {
        color.name: f"{color.get_argb(scheme) & 0xffffff:06x}"
        for color in MaterialDynamicColors().all_colors
    }
    result = {
        re.sub(r"_([a-z])", lambda m: m[1].upper(), name): value
        for name, value in result.items()
    }
    def tint(hue,chroma,tone):
        return f"{Hct.from_hct(hue%360,chroma,tone).to_int() & 0xffffff:06x}"
    result["terminalBackground"] = "010304"
    result["sampleBase"] = f"{base.to_int() & 0xffffff:06x}"
    result["sampleAccent"] = f"{seed.to_int() & 0xffffff:06x}"
    for role,tone in {"surface":10,"background":10,"surfaceDim":8,"surfaceContainer":14,
                      "surfaceContainerHigh":19,"surfaceContainerHighest":23}.items():
        result[role] = tint(base.hue,min(base.chroma,24),tone)
    result["primary"] = tint(seed.hue,min(seed.chroma,65),79)
    result["terminalMuted"] = tint(seed.hue,min(seed.chroma,24),65)
    result["aura"] = tint(seed.hue,min(seed.chroma*1.25,90),60)
    accents = {"red":25,"peach":55,"yellow":95,"green":145,"teal":185,"blue":255,"mauve":315}
    for name,hue in accents.items():
        delta = (seed.hue-hue+180)%360-180
        result[name] = tint(hue+delta*.19, min(52,28+seed.chroma*.44),76)
    for index,name in enumerate(["surfaceContainerHigh","red","green","yellow","blue","mauve","teal","onSurface"]):
        result[f"term{index}"] = result[name]
        color = Hct.from_int(int("ff"+result[name],16))
        result[f"term{index+8}"] = tint(color.hue,color.chroma,52 if index==0 else min(96,color.tone+11))
    for name, role in {"link": "primary", "negative": "red", "neutral": "yellow",
                       "positive": "green", "visited": "mauve"}.items():
        result[f"k{name}"] = result[f"k{name}Selection"] = result[role]
    return result


def render(root, destination, colors):
    targets = {
        "current-theme.conf": ("kitty.conf", ""),
        "zsh-colors.zsh": ("zsh-colors.zsh", ""),
        "starship.toml": ("starship.toml", ""),
        "gtk.css": ("gtk.css", "#"),
        "thunar.css": ("thunar.css", "#"),
        "qtdark.colors": ("wallpaper.colors", "#"),
        "rofi.rasi": ("rofi.rasi", "#"),
    }
    for source, (output, prefix) in targets.items():
        template = (root / "templates" / source).read_text()
        content = re.sub(r"{{\s*(?:\$)?(\w+)(?:\.hex)?\s*}}",
                         lambda match: prefix + colors[match[1]], template)
        (destination / output).write_text(content)
    btop = {"main_bg":"surface","main_fg":"onSurface","title":"primary","hi_fg":"primary",
            "selected_bg":"surfaceContainerHigh","selected_fg":"primary","inactive_fg":"outline",
            "graph_text":"secondary","meter_bg":"outlineVariant","proc_misc":"tertiary",
            "cpu_box":"primary","mem_box":"green","net_box":"mauve","proc_box":"blue","div_line":"outlineVariant"}
    for metric in "temp cpu free cached available used download upload process".split():
        for suffix,role in zip(("start","mid","end"),("secondary","primary","tertiary")):
            btop[metric+"_"+suffix] = role
    (destination/"native.theme").write_text("".join(f"theme[{k}]=#{colors[v]}\n" for k,v in btop.items()))
    sequences = []
    for code, name in [(10, "onSurface"), (11, "terminalBackground"), (12, "secondary"),
                       (17, "secondary"), (19, "terminalBackground")]:
        sequences.append(f"\x1b]{code};#{colors[name]}\x1b\\")
    for index in range(16):
        sequences.append(f"\x1b]4;{index};#{colors[f'term{index}']}\x1b\\")
    (destination / "sequences.txt").write_text("".join(sequences))
    lua = "\n".join(f'    {name} = "{color}",' for name, color in colors.items())
    (destination / "current.lua").write_text("return {\n" + lua + "\n}\n")
    render_styles(root, destination, colors, read_theme(root))
    (destination / "waybar.css").write_text(
        f"@define-color desktop_bg #{colors['surface']};\n"
        f"@define-color desktop_fg #{colors['onSurface']};\n"
        f"@define-color desktop_accent #{colors['primary']};\n"
    )
    (destination / "palette.json").write_text(json.dumps(colors))


if __name__ == "__main__":
    render(Path(__file__).resolve().parents[1], Path(sys.argv[2]), palette(sys.argv[1]))
