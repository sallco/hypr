mod images;
mod lyrics;
mod theme;

use anyhow::{Result, bail, ensure};
use std::{
    env, fs,
    io::Write,
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

fn config_root() -> Result<PathBuf> {
    if let Some(path) = env::var_os("HYPR_NATIVE_ROOT") {
        return Ok(path.into());
    }
    let config = match env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => {
            PathBuf::from(env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("HOME no disponible"))?)
                .join(".config")
        }
    };
    Ok(config.join("hypr-native"))
}

fn state_root() -> Result<PathBuf> {
    let state = match env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => {
            PathBuf::from(env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("HOME no disponible"))?)
                .join(".local/state")
        }
    };
    Ok(state.join("hypr-native"))
}

fn lock(path: &Path, operation: i32) -> Result<Option<fs::File>> {
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    // The descriptor stays open for the lifetime of the lock guard.
    if unsafe { libc::flock(file.as_raw_fd(), operation) } == 0 {
        return Ok(Some(file));
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error.into())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("ruta sin directorio padre"))?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    if let Ok(old) = fs::metadata(path) {
        temp.as_file().set_permissions(old.permissions())?;
    }
    temp.write_all(bytes)?;
    temp.persist(path)?;
    Ok(())
}

fn refresh_kitty(path: &Path) -> Result<()> {
    let payload = fs::read(path)?;
    let uid = unsafe { libc::getuid() };
    let mut seen = std::collections::HashSet::new();
    let mut count = 0;
    for entry in fs::read_dir("/proc")?.flatten() {
        let process = entry.path();
        if !process.metadata().is_ok_and(|meta| meta.uid() == uid)
            || !fs::read_to_string(process.join("comm")).is_ok_and(|name| name.trim() == "kitty")
        {
            continue;
        }
        let Ok(open) = fs::read_dir(process.join("fdinfo")) else {
            continue;
        };
        for item in open.flatten() {
            let Ok(info) = fs::read_to_string(item.path()) else {
                continue;
            };
            let Some(index) = info
                .lines()
                .find_map(|line| line.strip_prefix("tty-index:"))
                .and_then(|value| value.trim().parse::<u32>().ok())
            else {
                continue;
            };
            if !seen.insert(index) {
                continue;
            }
            let Ok(mut tty) = fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_NOFOLLOW)
                .open(format!("/dev/pts/{index}"))
            else {
                continue;
            };
            if tty
                .metadata()
                .is_ok_and(|meta| meta.uid() == uid && meta.file_type().is_char_device())
                && tty.write_all(&payload).is_ok()
            {
                count += 1;
            }
        }
    }
    println!("Kitty: {count}");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let action = args
        .first()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let params: Vec<_> = args.iter().skip(1).map(Path::new).collect();
    match (action, params.as_slice()) {
        ("palette", [image, destination]) => {
            theme::palette(&config_root()?, &state_root()?, image, destination)
        }
        ("seed-cache", [image, palette]) => theme::seed_cache(&state_root()?, image, palette),
        ("theme", [state, config]) => theme::reload(&config_root()?, state, config),
        ("thumbs", [source, cache]) => images::thumbnails(source, cache),
        ("kitty", [file]) => refresh_kitty(file),
        ("lyrics-read", [artist, title]) => {
            let path = state_root()?.join("lyrics");
            let lines = lyrics::read(&path, &artist.to_string_lossy(), &title.to_string_lossy());
            println!("{}", serde_json::to_string(&lines)?);
            Ok(())
        }
        ("lyrics-link", [artist, title, file]) => {
            ensure!(!title.as_os_str().is_empty(), "el título es obligatorio");
            lyrics::link(
                &state_root()?.join("lyrics"),
                &artist.to_string_lossy(),
                &title.to_string_lossy(),
                file,
            )
        }
        _ => bail!(
            "Uso: hypr-native-tools palette|seed-cache|theme|thumbs|kitty|lyrics-read|lyrics-link"
        ),
    }
}
