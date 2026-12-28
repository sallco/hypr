use anyhow::{Result, ensure};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};
use unicode_casefold::UnicodeCaseFold;

const LIMIT: u64 = 512_000;
static STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[(\d+):(\d{1,2}(?:[.:]\d+)?)\]").unwrap());

fn fold(value: &str) -> String {
    value.case_fold().collect()
}

fn quoted_ascii(value: &str) -> String {
    let quoted = serde_json::to_string(value).expect("string JSON");
    quoted
        .chars()
        .map(|c| {
            if c <= '\u{7e}' {
                c.to_string()
            } else {
                c.encode_utf16(&mut [0; 2])
                    .iter()
                    .map(|unit| format!("\\u{unit:04x}"))
                    .collect()
            }
        })
        .collect()
}

fn linked(folder: &Path, artist: &str, title: &str) -> PathBuf {
    // Preserve the identifiers written by the original Python utility.
    let key = format!(
        "[{}, {}]",
        quoted_ascii(fold(artist).trim()),
        quoted_ascii(fold(title).trim())
    );
    folder
        .join("linked")
        .join(format!("{:x}.lrc", Sha256::digest(key.as_bytes())))
}

fn parse(text: &str, offset: i64) -> Vec<(i64, String)> {
    let mut result = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let content = STAMP.replace_all(line, "").trim().to_owned();
        for stamp in STAMP.captures_iter(line) {
            if let (Ok(minutes), Ok(seconds)) = (
                stamp[1].parse::<f64>(),
                stamp[2].replace(':', ".").parse::<f64>(),
            ) && minutes.is_finite()
                && seconds.is_finite()
            {
                result.push((
                    ((minutes * 60.0 + seconds) * 1000.0) as i64 - offset,
                    content.clone(),
                ));
            }
        }
    }
    result.sort_by_key(|line| line.0);
    result
}

pub fn read(folder: &Path, artist: &str, title: &str) -> Vec<(i64, String)> {
    try_read(folder, artist, title).unwrap_or_default()
}

fn try_read(folder: &Path, artist: &str, title: &str) -> Option<Vec<(i64, String)>> {
    if title.is_empty() {
        return None;
    }
    let key = format!("{artist} - {title}");
    let mut path = linked(folder, artist, title);
    if !path.is_file() && key.len() <= 250 {
        path = folder.join(format!("{}.lrc", key.replace('/', "_")));
    }
    let mut offset = 0;
    if !path.is_file() {
        let data: serde_json::Value =
            serde_json::from_slice(&fs::read(folder.join("lyrics_map.json")).ok()?).ok()?;
        let entry = data
            .as_object()?
            .iter()
            .find(|(name, _)| fold(name) == fold(&key))?
            .1;
        let backend = entry["backend"].as_str()?;
        let id = entry["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| entry["id"].as_u64().map(|n| n.to_string()))?;
        if !matches!(backend, "LRCLIB" | "NetEase")
            || id.is_empty()
            || !id.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        path = folder.join(backend).join(format!("{id}.lrc"));
        offset = entry["offset"]
            .as_i64()
            .or_else(|| entry["offset"].as_str()?.parse().ok())
            .unwrap_or(0);
    }
    if fs::metadata(&path).ok()?.len() > LIMIT {
        return None;
    }
    Some(parse(
        &String::from_utf8_lossy(&fs::read(path).ok()?),
        offset,
    ))
}

pub fn link(folder: &Path, artist: &str, title: &str, source: &Path) -> Result<()> {
    ensure!(
        source.is_file() && fs::metadata(source)?.len() <= LIMIT,
        "archivo LRC no válido"
    );
    let text = fs::read_to_string(source)?;
    ensure!(
        !parse(&text, 0).is_empty(),
        "el archivo no contiene marcas de tiempo LRC"
    );
    let path = linked(folder, artist, title);
    fs::create_dir_all(path.parent().unwrap())?;
    crate::write_atomic(&path, text.trim_start_matches('\u{feff}').as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognizes_fractional_and_repeated_timestamps() {
        assert_eq!(
            parse("[00:03.20][00:02:50] texto", 50),
            vec![(2450, "texto".into()), (3150, "texto".into())]
        );
    }
}
