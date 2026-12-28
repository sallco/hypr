use anyhow::{Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

const THUMB: (u32, u32) = (720, 928);

pub fn read(path: &Path, orient: bool) -> Result<DynamicImage> {
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = orient.then(|| decoder.orientation()).transpose()?;
    let mut image =
        DynamicImage::from_decoder(decoder).with_context(|| path.display().to_string())?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(image)
}

fn entries(path: &Path, items: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(path)?.flatten() {
        let kind = entry.file_type()?;
        if kind.is_dir() {
            entries(&entry.path(), items)?;
        } else if kind.is_file()
            && entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|suffix| {
                    matches!(
                        suffix.to_ascii_lowercase().as_str(),
                        "jpg" | "jpeg" | "png" | "webp"
                    )
                })
        {
            items.push(entry.path());
        }
    }
    Ok(())
}

fn modified(path: &Path) -> Result<SystemTime> {
    Ok(fs::metadata(path)?.modified()?)
}

fn thumbnail(path: &Path, source: &Path, cache: &Path) -> Result<()> {
    let relative = path.strip_prefix(source)?;
    let mut name = relative.as_os_str().to_os_string();
    name.push(".jpg");
    let destination = cache.join(name);
    let stamp = modified(path)?;
    if modified(&destination).is_ok_and(|old| old == stamp)
        && image::image_dimensions(&destination).is_ok_and(|size| size == THUMB)
    {
        return Ok(());
    }
    let parent = destination
        .parent()
        .context("destino de miniatura inválido")?;
    fs::create_dir_all(parent)?;
    let image = read(path, true)?
        .resize_to_fill(THUMB.0, THUMB.1, FilterType::Lanczos3)
        .to_rgb8();
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut temp, 92).encode_image(&image)?;
    temp.as_file()
        .set_times(fs::FileTimes::new().set_accessed(stamp).set_modified(stamp))?;
    temp.persist(destination)?;
    Ok(())
}

pub fn thumbnails(source: &Path, cache: &Path) -> Result<()> {
    fs::create_dir_all(cache)?;
    let Some(_lock) = crate::lock(&cache.join(".lock"), libc::LOCK_EX | libc::LOCK_NB)? else {
        return Ok(());
    };
    let mut items = Vec::new();
    entries(source, &mut items)?;
    std::thread::scope(|scope| {
        for batch in items.chunks(items.len().div_ceil(2).max(1)) {
            scope.spawn(move || {
                for path in batch {
                    if let Err(error) = thumbnail(path, source, cache) {
                        eprintln!("{}: {error:#}", path.display());
                    }
                }
            });
        }
    });
    Ok(())
}
