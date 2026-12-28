use anyhow::{Context, Result, ensure};
use mcu_dynamiccolor::MaterialDynamicColors;
use mcu_hct::Hct;
use mcu_quantize::QuantizerCelebi;
use mcu_scheme::SchemeTonalSpot;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
    time::SystemTime,
};

type Colors = BTreeMap<String, String>;

static TEMPLATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{\s*\$?(\w+)(?:\.hex)?\s*\}\}").unwrap());
static UNDERSCORE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"_([a-z])").unwrap());

fn hex(value: u32) -> String {
    format!("{:06x}", value & 0xffffff)
}
fn tint(hue: f64, chroma: f64, tone: f64) -> String {
    hex(Hct::from(hue.rem_euclid(360.0), chroma, tone).to_int())
}

fn generate(path: &Path) -> Result<Colors> {
    let image = crate::images::read(path, false)?
        .resize(360, 360, image::imageops::FilterType::CatmullRom)
        .to_rgb8();
    let pixels: Vec<_> = image
        .pixels()
        .map(|p| u32::from_be_bytes([255, p[0], p[1], p[2]]))
        .collect();
    let counts = QuantizerCelebi::quantize(&pixels, 64);
    ensure!(!counts.is_empty(), "no hay colores en la imagen");
    let mut seeds: Vec<_> = counts
        .into_iter()
        .map(|(argb, count)| (Hct::from_int(argb), count))
        .collect();
    seeds.sort_by_key(|(h, _)| h.to_int());
    let total: u32 = seeds.iter().map(|(_, count)| count).sum();
    let weight = |hue: f64| -> f64 {
        seeds
            .iter()
            .filter(|(h, _)| ((h.hue() - hue + 180.0).rem_euclid(360.0) - 180.0).abs() < 16.0)
            .map(|(_, n)| f64::from(*n))
            .sum()
    };
    let is_base = |color: &Hct, n| color.chroma() > 7.0 && f64::from(n) >= f64::from(total) * 0.005;
    let best_base = |(h, n): &(Hct, u32)| weight(h.hue()) + f64::from(*n);
    let base = seeds
        .iter()
        .filter(|(h, n)| is_base(h, *n))
        .max_by(|a, b| best_base(a).total_cmp(&best_base(b)))
        .or_else(|| {
            seeds
                .iter()
                .max_by(|a, b| best_base(a).total_cmp(&best_base(b)))
        })
        .unwrap()
        .0;
    let accent_weight = |(h, _): &(Hct, u32)| weight(h.hue()).powf(0.4) * h.chroma();
    let seed = seeds
        .iter()
        .filter(|(h, n)| is_base(h, *n) && (20.0..92.0).contains(&h.tone()) && h.chroma() > 18.0)
        .max_by(|a, b| accent_weight(a).total_cmp(&accent_weight(b)))
        .map(|pair| pair.0)
        .unwrap_or(base);
    let scheme = SchemeTonalSpot::new(seed, true, 0.0);
    let mut colors: Colors = MaterialDynamicColors::all_colors()
        .into_iter()
        .map(|color| {
            let name = UNDERSCORE
                .replace_all(&color.name, |m: &regex::Captures| m[1].to_uppercase())
                .into_owned();
            (name, hex(color.get_argb(&scheme)))
        })
        .collect();
    colors.extend([
        ("terminalBackground".into(), "010304".into()),
        ("sampleBase".into(), hex(base.to_int())),
        ("sampleAccent".into(), hex(seed.to_int())),
    ]);
    for (role, tone) in [
        ("surface", 10.),
        ("background", 10.),
        ("surfaceDim", 8.),
        ("surfaceContainer", 14.),
        ("surfaceContainerHigh", 19.),
        ("surfaceContainerHighest", 23.),
    ] {
        colors.insert(role.into(), tint(base.hue(), base.chroma().min(24.), tone));
    }
    for (role, chroma, tone) in [
        ("primary", seed.chroma().min(65.), 79.),
        ("terminalMuted", seed.chroma().min(24.), 65.),
        ("aura", (seed.chroma() * 1.25).min(90.), 60.),
    ] {
        colors.insert(role.into(), tint(seed.hue(), chroma, tone));
    }
    for (name, hue) in [
        ("red", 25.),
        ("peach", 55.),
        ("yellow", 95.),
        ("green", 145.),
        ("teal", 185.),
        ("blue", 255.),
        ("mauve", 315.),
    ] {
        let delta = (seed.hue() - hue + 180.).rem_euclid(360.) - 180.;
        colors.insert(
            name.into(),
            tint(
                hue + delta * 0.19,
                (28. + seed.chroma() * 0.44).min(52.),
                76.,
            ),
        );
    }
    for (i, name) in [
        "surfaceContainerHigh",
        "red",
        "green",
        "yellow",
        "blue",
        "mauve",
        "teal",
        "onSurface",
    ]
    .into_iter()
    .enumerate()
    {
        let value = role(&colors, name)?.to_owned();
        let h = Hct::from_int(0xff000000 | u32::from_str_radix(&value, 16)?);
        colors.insert(format!("term{i}"), value);
        colors.insert(
            format!("term{}", i + 8),
            tint(
                h.hue(),
                h.chroma(),
                if i == 0 {
                    52.
                } else {
                    (h.tone() + 11.).min(96.)
                },
            ),
        );
    }
    for (name, key) in [
        ("link", "primary"),
        ("negative", "red"),
        ("neutral", "yellow"),
        ("positive", "green"),
        ("visited", "mauve"),
    ] {
        let value = role(&colors, key)?.to_owned();
        colors.insert(format!("k{name}"), value.clone());
        colors.insert(format!("k{name}Selection"), value);
    }
    Ok(colors)
}

fn role<'a>(colors: &'a Colors, key: &str) -> Result<&'a str> {
    colors
        .get(key)
        .map(String::as_str)
        .with_context(|| format!("falta el color {key}"))
}

fn cache_path(state: &Path, image: &Path) -> Result<PathBuf> {
    let mut digest = Sha256::new();
    io::copy(&mut fs::File::open(image)?, &mut digest)?;
    Ok(state
        .join("palette-cache")
        .join(format!("{:x}.json", digest.finalize())))
}

fn read_colors(bytes: &[u8]) -> Result<Colors> {
    let colors: Colors = serde_json::from_slice(bytes)?;
    ensure!(
        colors
            .values()
            .all(|value| value.len() == 6 && value.bytes().all(|c| c.is_ascii_hexdigit())),
        "paleta inválida"
    );
    Ok(colors)
}

pub fn seed_cache(state: &Path, image: &Path, palette: &Path) -> Result<()> {
    let raw = fs::read(palette)?;
    read_colors(&raw)?;
    let path = cache_path(state, image)?;
    fs::create_dir_all(path.parent().unwrap())?;
    crate::write_atomic(&path, &raw)
}

pub fn palette(root: &Path, state: &Path, image: &Path, destination: &Path) -> Result<()> {
    let path = cache_path(state, image)?;
    let colors = match fs::read(&path)
        .ok()
        .and_then(|data| read_colors(&data).ok())
    {
        Some(cached) => cached,
        None => {
            let fresh = generate(image)?;
            fs::create_dir_all(path.parent().unwrap())?;
            crate::write_atomic(&path, &serde_json::to_vec(&fresh)?)?;
            fresh
        }
    };
    render_palette(root, destination, &colors)?;
    render_styles(root, destination, &colors, &read_theme(root)?)
}

fn substitute(text: &str, mut value: impl FnMut(&str) -> Result<String>) -> Result<String> {
    let mut result = String::new();
    let mut previous = 0;
    for m in TEMPLATE.captures_iter(text) {
        let range = m.get(0).unwrap();
        result.push_str(&text[previous..range.start()]);
        result.push_str(&value(&m[1])?);
        previous = range.end();
    }
    result.push_str(&text[previous..]);
    Ok(result)
}

fn render_palette(root: &Path, dest: &Path, colors: &Colors) -> Result<()> {
    for (name, file, prefix) in [
        ("current-theme.conf", "kitty.conf", ""),
        ("zsh-colors.zsh", "zsh-colors.zsh", ""),
        ("starship.toml", "starship.toml", ""),
        ("gtk.css", "gtk.css", "#"),
        ("thunar.css", "thunar.css", "#"),
        ("qtdark.colors", "wallpaper.colors", "#"),
        ("rofi.rasi", "rofi.rasi", "#"),
    ] {
        let template = fs::read_to_string(root.join("templates").join(name))?;
        fs::write(
            dest.join(file),
            substitute(&template, |key| {
                Ok(format!("{prefix}{}", role(colors, key)?))
            })?,
        )?;
    }
    let mut btop = String::new();
    for (key, name) in [
        ("main_bg", "surface"),
        ("main_fg", "onSurface"),
        ("title", "primary"),
        ("hi_fg", "primary"),
        ("selected_bg", "surfaceContainerHigh"),
        ("selected_fg", "primary"),
        ("inactive_fg", "outline"),
        ("graph_text", "secondary"),
        ("meter_bg", "outlineVariant"),
        ("proc_misc", "tertiary"),
        ("cpu_box", "green"),
        ("mem_box", "mauve"),
        ("net_box", "blue"),
        ("proc_box", "yellow"),
        ("div_line", "outlineVariant"),
    ] {
        btop.push_str(&format!("theme[{key}]=#{}\n", role(colors, name)?));
    }
    for metric in [
        "temp",
        "cpu",
        "free",
        "cached",
        "available",
        "used",
        "download",
        "upload",
        "process",
    ] {
        for (suffix, name) in [
            ("start", "secondary"),
            ("mid", "primary"),
            ("end", "tertiary"),
        ] {
            btop.push_str(&format!(
                "theme[{metric}_{suffix}]=#{}\n",
                role(colors, name)?
            ));
        }
    }
    fs::write(dest.join("native.theme"), btop)?;
    let mut escapes = String::new();
    for (code, name) in [
        (10, "onSurface"),
        (11, "terminalBackground"),
        (12, "secondary"),
        (17, "primary"),
        (19, "terminalBackground"),
    ] {
        escapes.push_str(&format!("\x1b]{code};#{}\x1b\\", role(colors, name)?));
    }
    for i in 0..16 {
        escapes.push_str(&format!(
            "\x1b]4;{i};#{}\x1b\\",
            role(colors, &format!("term{i}"))?
        ));
    }
    fs::write(dest.join("sequences.txt"), escapes)?;
    let lua = colors
        .iter()
        .map(|(name, value)| format!("    {name} = \"{value}\",\n"))
        .collect::<String>();
    fs::write(dest.join("current.lua"), format!("return {{\n{lua}}}\n"))?;
    fs::write(
        dest.join("waybar.css"),
        format!(
            "@define-color desktop_bg #{};\n@define-color desktop_fg #{};\n@define-color desktop_accent #{};\n",
            role(colors, "surface")?,
            role(colors, "onSurface")?,
            role(colors, "primary")?
        ),
    )?;
    fs::write(dest.join("palette.json"), serde_json::to_vec(colors)?)?;
    Ok(())
}

fn read_theme(root: &Path) -> Result<toml::Table> {
    Ok(toml::from_str(&fs::read_to_string(
        root.join("theme.toml"),
    )?)?)
}

fn table<'a>(theme: &'a toml::Table, key: &str) -> Result<&'a toml::Table> {
    theme
        .get(key)
        .and_then(toml::Value::as_table)
        .with_context(|| format!("falta [{key}] en el tema"))
}

fn string<'a>(values: &'a toml::Table, key: &str) -> Result<&'a str> {
    values
        .get(key)
        .and_then(toml::Value::as_str)
        .with_context(|| format!("falta {key} en el tema"))
}

fn number(values: &toml::Table, key: &str) -> Result<String> {
    values
        .get(key)
        .filter(|value| value.is_float() || value.is_integer())
        .map(toml::Value::to_string)
        .with_context(|| format!("{key} debe ser numérico"))
}

fn render_styles(root: &Path, dest: &Path, colors: &Colors, theme: &toml::Table) -> Result<()> {
    let fonts = table(theme, "fonts")?;
    let glass = table(theme, "glass")?;
    let lock = table(theme, "lock_field")?;
    let quote = |font: &str| Ok::<_, anyhow::Error>(serde_json::to_string(string(fonts, font)?)?);
    let panel = substitute(
        &fs::read_to_string(root.join("templates/panel-surface.css"))?,
        |key| match key {
            "panel_font" => quote("panels"),
            "music_title" | "music_time" | "music_artist" => quote(key),
            _ => number(glass, key),
        },
    )?;
    fs::write(dest.join("panel-surface.css"), panel)?;
    fs::write(
        dest.join("waybar-fonts.css"),
        format!(
            "* {{ font-family: {}, monospace; }}\n#keyboard-state label.numlock {{ font-family: {}, sans-serif; }}\n",
            quote("waybar")?,
            quote("waybar_symbols")?
        ),
    )?;
    fs::write(
        dest.join("rofi-fonts.rasi"),
        format!("* {{ font: {}; }}\n", quote("rofi")?),
    )?;
    fs::write(
        dest.join("kitty-fonts.conf"),
        format!(
            "font_family {}\nfont_size {}\n",
            string(fonts, "kitty_family")?,
            number(fonts, "kitty_size")?
        ),
    )?;
    fs::write(
        dest.join("fuzzel.ini"),
        substitute(
            &fs::read_to_string(root.join("templates/fuzzel.ini"))?,
            |key| {
                Ok(if key == "fuzzel_font" {
                    string(fonts, "fuzzel")?
                } else {
                    role(colors, key)?
                }
                .into())
            },
        )?,
    )?;
    let mut variables = String::new();
    for (name, key) in [
        ("accent", "primary"),
        ("lock_bg", "surface"),
        ("lock_text", "onSurface"),
        ("lock_muted", "onSurfaceVariant"),
        ("lock_error", "error"),
    ] {
        variables.push_str(&format!("${name} = rgb({})\n", role(colors, key)?));
    }
    variables.push_str(&format!(
        "$panel_font = {}\n$lock_icon_font = {}\n$panel_radius = {}\n",
        string(fonts, "panels")?,
        string(fonts, "lock_symbols")?,
        number(glass, "radius")?
    ));
    for (name, key, setting) in [
        ("panel_surface", "surface", "surface_opacity"),
        ("panel_border", "primary", "border_opacity"),
    ] {
        let opacity: f64 = number(lock, setting)?.parse()?;
        ensure!((0.0..=1.0).contains(&opacity), "opacidad fuera de rango");
        variables.push_str(&format!(
            "${name} = rgba({}{:02x})\n",
            role(colors, key)?,
            (opacity * 255.).round_ties_even() as u8
        ));
    }
    fs::write(dest.join("lock-colors.conf"), variables)?;
    Ok(())
}

fn edit_file(path: &Path, regex: &Regex, new: &str) -> Result<()> {
    if path.is_file() {
        let current = fs::read_to_string(path)?;
        let result = regex.replace_all(&current, regex::NoExpand(new));
        if result != current {
            crate::write_atomic(path, result.as_bytes())?;
        }
    }
    Ok(())
}

pub fn reload(root: &Path, state: &Path, config: &Path) -> Result<()> {
    let _lock = crate::lock(&state.join("wallpaper.lock"), libc::LOCK_EX)?;
    let destination = state.join("theme");
    let colors_file = destination.join("palette.json");
    let colors = read_colors(&fs::read(&colors_file)?)?;
    let theme = read_theme(root)?;
    let staged = tempfile::tempdir_in(state)?;
    render_styles(root, staged.path(), &colors, &theme)?;
    let fonts = table(&theme, "fonts")?;
    let gtk = string(fonts, "gtk")?;
    let gtk_key = Regex::new(r"(?m)^gtk-font-name=.*$")?;
    for version in ["gtk-3.0", "gtk-4.0"] {
        edit_file(
            &config.join(version).join("settings.ini"),
            &gtk_key,
            &format!("gtk-font-name={gtk}"),
        )?;
    }
    let status = Command::new("gsettings")
        .args([
            "set",
            "org.gnome.desktop.interface",
            "font-name",
            &gtk.replacen(',', "", 1),
        ])
        .status()?;
    ensure!(status.success(), "gsettings rechazó el cambio de fuente");
    edit_file(
        &config.join("kdeglobals"),
        &Regex::new(r"(?m)^font=[^,]*,[^,]*,")?,
        &format!(
            "font={},{},",
            string(fonts, "kde_family")?,
            number(fonts, "kde_size")?
        ),
    )?;
    for file in fs::read_dir(staged.path())? {
        let file = file?;
        fs::rename(file.path(), destination.join(file.file_name()))?;
    }
    for changed in [colors_file, destination.join("waybar.css")] {
        fs::File::options()
            .write(true)
            .open(changed)?
            .set_modified(SystemTime::now())?;
    }
    Ok(())
}
