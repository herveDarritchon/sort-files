//! Conversion d'images (WebP sans perte, via cwebp) et d'audio (OGG/Opus 192 kbps, via ffmpeg).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Media {
    Image,
    Audio,
}

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff"];
const AUDIO: &[&str] = &["mp3", "wav", "flac", "m4a", "aac", "aif", "aiff", "wma"];

/// Type convertible d'après l'extension (insensible à la casse).
pub fn classify_ext(path: &Path) -> Option<Media> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if IMAGES.contains(&ext.as_str()) {
        Some(Media::Image)
    } else if AUDIO.contains(&ext.as_str()) {
        Some(Media::Audio)
    } else {
        None
    }
}

/// Nom du fichier converti (extension remplacée par `.webp` / `.ogg`).
pub fn target_name(name: &Path, media: Media) -> PathBuf {
    name.with_extension(match media {
        Media::Image => "webp",
        Media::Audio => "ogg",
    })
}

fn has_tool(name: &str, flag: &str) -> bool {
    Command::new(name)
        .arg(flag)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Outils requis : message d'erreur si manquants.
pub fn check_tools() -> Result<(), String> {
    if !has_tool("cwebp", "-version") {
        return Err("--compress nécessite cwebp (introuvable dans le PATH).".into());
    }
    if !has_tool("ffmpeg", "-version") {
        return Err("--compress nécessite ffmpeg (introuvable dans le PATH).".into());
    }
    Ok(())
}

/// Convertit `src` vers `tmp` (jamais de remplacement : `tmp` est supprimé avant).
pub fn convert(src: &Path, tmp: &Path, media: Media) -> Result<(), String> {
    let mut cmd = match media {
        Media::Image => {
            let mut c = Command::new("cwebp");
            c.args(["-quiet", "-lossless", "-z", "6", "-metadata", "all"])
                .arg(src)
                .arg("-o")
                .arg(tmp);
            c
        }
        Media::Audio => {
            let mut c = Command::new("ffmpeg");
            c.args(["-nostdin", "-loglevel", "error", "-i"])
                .arg(src)
                .args([
                    "-vn",
                    "-c:a",
                    "libopus",
                    "-b:a",
                    "192k",
                    "-map_metadata",
                    "0",
                    "-f",
                    "ogg",
                ])
                .arg(tmp);
            c
        }
    };
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("conversion : {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "conversion échouée : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify() {
        assert_eq!(classify_ext(Path::new("a.PNG")), Some(Media::Image));
        assert_eq!(classify_ext(Path::new("a.mp3")), Some(Media::Audio));
        for n in ["a.gif", "a.webp", "a.ogg", "a.pdf", "a.docx", "a.txt", "a"] {
            assert_eq!(classify_ext(Path::new(n)), None, "{n}");
        }
    }

    #[test]
    fn names() {
        assert_eq!(
            target_name(Path::new("x.y.jpg"), Media::Image),
            Path::new("x.y.webp")
        );
        assert_eq!(
            target_name(Path::new("s.wav"), Media::Audio),
            Path::new("s.ogg")
        );
    }
}
