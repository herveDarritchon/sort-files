//! Conversion d'images (WebP sans perte, via cwebp) et d'audio (Ogg/Opus configurable, via ffmpeg/ffprobe).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Media {
    Image,
    Audio,
}

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff"];
const AUDIO: &[&str] = &[
    "mp3", "wav", "flac", "m4a", "aac", "aif", "aiff", "wma", "opus", "ogg",
];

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
    if !has_tool("ffprobe", "-version") {
        return Err(
            "--compress nécessite ffprobe, fourni avec ffmpeg (introuvable dans le PATH).".into(),
        );
    }
    Ok(())
}

/// Mode de débit variable de libopus (`-vbr`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Vbr {
    Off,
    On,
    Constrained,
}

impl Vbr {
    pub fn as_str(self) -> &'static str {
        match self {
            Vbr::Off => "off",
            Vbr::On => "on",
            Vbr::Constrained => "constrained",
        }
    }
}

/// Débit cible par défaut (rétrocompatibilité : 192 kbit/s).
pub const DEFAULT_BITRATE_BPS: u32 = 192_000;
const MIN_BITRATE_BPS: u32 = 6_000;
const MAX_BITRATE_BPS: u32 = 510_000;
/// Un flux Opus dont le débit dépasse la cible de plus de 10 % est réencodé.
const BITRATE_TOLERANCE_PCT: u64 = 110;

/// Paramètres d'encodage audio (Ogg/Opus). `None` = valeur par défaut de libopus / du flux source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AudioOptions {
    pub bitrate_bps: u32,
    pub vbr: Option<Vbr>,
    pub compression_level: Option<u8>,
    pub channels: Option<u8>,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            bitrate_bps: DEFAULT_BITRATE_BPS,
            vbr: None,
            compression_level: None,
            channels: None,
        }
    }
}

impl AudioOptions {
    /// Valide les valeurs brutes (CLI ou JSON) ; `None` = option absente.
    pub fn from_raw(
        bitrate: Option<&str>,
        vbr: Option<Vbr>,
        compression_level: Option<u8>,
        channels: Option<u8>,
    ) -> Result<Self, String> {
        if let Some(l) = compression_level
            && l > 10
        {
            return Err(format!(
                "--audio-compression-level doit être compris entre 0 et 10 (reçu : {l})."
            ));
        }
        if let Some(c) = channels
            && !(1..=2).contains(&c)
        {
            return Err(format!("--audio-channels doit valoir 1 ou 2 (reçu : {c})."));
        }
        Ok(Self {
            bitrate_bps: match bitrate {
                Some(b) => parse_bitrate(b)?,
                None => DEFAULT_BITRATE_BPS,
            },
            vbr,
            compression_level,
            channels,
        })
    }

    /// Débit au format ffmpeg : `64k` si multiple de 1000, sinon en bit/s.
    fn bitrate_arg(&self) -> String {
        if self.bitrate_bps.is_multiple_of(1000) {
            format!("{}k", self.bitrate_bps / 1000)
        } else {
            self.bitrate_bps.to_string()
        }
    }
}

/// `64k`, `64K` (kbit/s) ou `64000` (bit/s), entre 6k et 510k.
pub fn parse_bitrate(raw: &str) -> Result<u32, String> {
    let invalid = || {
        format!(
            "Débit audio invalide « {raw} » (attendu : un nombre, avec suffixe k pour kbit/s, ex. 64k ou 64000)."
        )
    };
    let s = raw.trim();
    let (digits, mult) = match s.strip_suffix(['k', 'K']) {
        Some(d) => (d, 1000u64),
        None => (s, 1u64),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let bps = digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(mult))
        .ok_or_else(invalid)?;
    if bps < MIN_BITRATE_BPS as u64 || bps > MAX_BITRATE_BPS as u64 {
        return Err(format!(
            "Débit audio « {raw} » hors limites (Opus : de 6k à 510k)."
        ));
    }
    Ok(bps as u32)
}

/// Caractéristiques du premier flux audio, relevées par ffprobe.
#[derive(Clone, PartialEq, Debug)]
pub struct AudioInfo {
    pub codec: String,
    pub container: String,
    pub bit_rate: Option<u64>,
    pub channels: Option<u8>,
}

/// Stratégie retenue pour un fichier audio.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioPlan {
    /// Réencodage Opus au débit demandé.
    Reencode,
    /// Flux Opus déjà conforme : copie sans perte vers un conteneur Ogg.
    Remux,
    /// Déjà Ogg/Opus conforme : à déplacer sans toucher au flux.
    AlreadyOptimal,
}

/// Décision pure (testable sans ffmpeg). L'extension ne sert qu'à nommer la sortie : le codec et
/// le conteneur sondés font foi.
pub fn plan_audio(info: &AudioInfo, src_is_ogg: bool, opts: &AudioOptions) -> AudioPlan {
    let ogg_opus = info.codec == "opus" && info.container.split(',').any(|c| c == "ogg");
    let bitrate_ok = info
        .bit_rate
        .is_some_and(|b| b * 100 <= opts.bitrate_bps as u64 * BITRATE_TOLERANCE_PCT);
    let channels_ok = match (opts.channels, info.channels) {
        (None, _) => true,
        (Some(want), Some(have)) => want == have,
        (Some(_), None) => false,
    };
    match (ogg_opus && bitrate_ok && channels_ok, src_is_ogg) {
        (false, _) => AudioPlan::Reencode,
        (true, true) => AudioPlan::AlreadyOptimal,
        (true, false) => AudioPlan::Remux,
    }
}

/// Sonde le premier flux audio de `path` avec ffprobe.
pub fn probe(path: &Path) -> Result<AudioInfo, String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,bit_rate,channels:format=format_name,bit_rate,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("ffprobe : {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "fichier audio illisible : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    parse_probe(&String::from_utf8_lossy(&out.stdout), size)
}

fn num(v: Option<&serde_json::Value>) -> Option<u64> {
    let v = v?;
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

/// Interprète la sortie JSON de ffprobe ; `size` sert à estimer le débit s'il n'est pas déclaré.
fn parse_probe(json: &str, size: u64) -> Result<AudioInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("sortie ffprobe invalide : {e}"))?;
    let stream = v
        .pointer("/streams/0")
        .ok_or("aucun flux audio dans le fichier")?;
    let format = v.get("format");
    let duration = format
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str()?.parse::<f64>().ok())
        .filter(|d| *d > 0.0);
    let bit_rate = num(stream.get("bit_rate"))
        .or_else(|| num(format.and_then(|f| f.get("bit_rate"))))
        .or_else(|| duration.map(|d| (size as f64 * 8.0 / d) as u64));
    Ok(AudioInfo {
        codec: stream
            .get("codec_name")
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .to_string(),
        container: format
            .and_then(|f| f.get("format_name"))
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .to_string(),
        bit_rate,
        channels: num(stream.get("channels")).and_then(|c| u8::try_from(c).ok()),
    })
}

/// Arguments ffmpeg d'une conversion audio (pas de shell : chaque élément est un argument).
pub fn audio_args(src: &Path, tmp: &Path, plan: AudioPlan, opts: &AudioOptions) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-nostdin", "-hide_banner", "-loglevel", "error", "-i"]
        .iter()
        .map(OsString::from)
        .collect();
    a.push(src.into());
    a.extend(["-map", "0:a:0"].map(OsString::from));
    if plan == AudioPlan::Remux {
        a.extend(["-c:a", "copy"].map(OsString::from));
    } else {
        a.extend(["-c:a", "libopus", "-b:a"].map(OsString::from));
        a.push(opts.bitrate_arg().into());
        if let Some(c) = opts.channels {
            a.extend(["-ac".to_string(), c.to_string()].map(OsString::from));
        }
        if let Some(v) = opts.vbr {
            a.extend(["-vbr", v.as_str()].map(OsString::from));
        }
        if let Some(l) = opts.compression_level {
            a.extend(["-compression_level".to_string(), l.to_string()].map(OsString::from));
        }
        a.extend(["-application", "audio"].map(OsString::from));
    }
    a.extend(["-map_metadata", "0", "-f", "ogg"].map(OsString::from));
    a.push(tmp.into());
    a
}

/// Convertit `src` vers `tmp` (jamais de remplacement : `tmp` est supprimé avant).
pub fn convert(src: &Path, tmp: &Path, spec: Spec) -> Result<(), String> {
    let mut cmd = match spec {
        Spec::Image => {
            let mut c = Command::new("cwebp");
            c.args(["-quiet", "-lossless", "-z", "6", "-metadata", "all"])
                .arg(src)
                .arg("-o")
                .arg(tmp);
            c
        }
        Spec::Audio(plan, opts) => {
            let mut c = Command::new("ffmpeg");
            c.args(audio_args(src, tmp, plan, &opts));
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

/// Conversion à réaliser.
#[derive(Clone, Copy, Debug)]
pub enum Spec {
    Image,
    Audio(AudioPlan, AudioOptions),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify() {
        assert_eq!(classify_ext(Path::new("a.PNG")), Some(Media::Image));
        assert_eq!(classify_ext(Path::new("a.mp3")), Some(Media::Audio));
        for n in ["a.opus", "a.OPUS", "a.ogg", "a.Ogg"] {
            assert_eq!(classify_ext(Path::new(n)), Some(Media::Audio), "{n}");
        }
        for n in ["a.gif", "a.webp", "a.pdf", "a.docx", "a.txt", "a"] {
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

    fn info(codec: &str, container: &str, br: Option<u64>, ch: Option<u8>) -> AudioInfo {
        AudioInfo {
            codec: codec.into(),
            container: container.into(),
            bit_rate: br,
            channels: ch,
        }
    }

    #[test]
    fn bitrate_parsing() {
        assert_eq!(parse_bitrate("64k"), Ok(64_000));
        assert_eq!(parse_bitrate("64K"), Ok(64_000));
        assert_eq!(parse_bitrate("64000"), Ok(64_000));
        assert_eq!(parse_bitrate("510k"), Ok(510_000));
        for bad in [
            "", "k", "abc", "-64k", "64kb", "5k", "600k", "64.5k", "1e3k",
        ] {
            assert!(parse_bitrate(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn options_validation() {
        let d = AudioOptions::from_raw(None, None, None, None).unwrap();
        assert_eq!(d, AudioOptions::default());
        assert_eq!(d.bitrate_bps, 192_000);
        assert!(AudioOptions::from_raw(None, None, Some(11), None).is_err());
        assert!(AudioOptions::from_raw(None, None, Some(10), Some(2)).is_ok());
        assert!(AudioOptions::from_raw(None, None, None, Some(3)).is_err());
        assert!(AudioOptions::from_raw(None, None, None, Some(0)).is_err());
        assert!(AudioOptions::from_raw(Some("zz"), None, None, None).is_err());
    }

    #[test]
    fn plan_table() {
        let o = AudioOptions::from_raw(Some("64k"), None, None, None).unwrap();
        let low = info("opus", "ogg", Some(60_000), Some(2));
        assert_eq!(plan_audio(&low, true, &o), AudioPlan::AlreadyOptimal);
        assert_eq!(plan_audio(&low, false, &o), AudioPlan::Remux);
        // Tolérance de 10 % : 70 400 passe, 70 401 non.
        assert_eq!(
            plan_audio(&info("opus", "ogg", Some(70_400), None), false, &o),
            AudioPlan::Remux
        );
        let high = info("opus", "ogg", Some(70_401), Some(2));
        assert_eq!(plan_audio(&high, false, &o), AudioPlan::Reencode);
        // Débit inconnu, autre codec ou autre conteneur : réencodage.
        for i in [
            info("opus", "ogg", None, Some(2)),
            info("vorbis", "ogg", Some(32_000), Some(2)),
            info("opus", "matroska,webm", Some(32_000), Some(2)),
            info("mp3", "mp3", Some(32_000), Some(2)),
        ] {
            assert_eq!(plan_audio(&i, false, &o), AudioPlan::Reencode, "{i:?}");
        }
        // Canaux demandés différents : réencodage.
        let mono = AudioOptions::from_raw(Some("64k"), None, None, Some(1)).unwrap();
        assert_eq!(plan_audio(&low, true, &mono), AudioPlan::Reencode);
        let stereo = AudioOptions::from_raw(Some("64k"), None, None, Some(2)).unwrap();
        assert_eq!(plan_audio(&low, true, &stereo), AudioPlan::AlreadyOptimal);
    }

    fn args(plan: AudioPlan, o: &AudioOptions) -> Vec<String> {
        audio_args(Path::new("in put é.opus"), Path::new("t.ogg"), plan, o)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn ffmpeg_args_default_keeps_legacy_encoding() {
        let a = args(AudioPlan::Reencode, &AudioOptions::default());
        assert_eq!(
            a.join(" "),
            "-nostdin -hide_banner -loglevel error -i in put é.opus -map 0:a:0 -c:a libopus \
             -b:a 192k -application audio -map_metadata 0 -f ogg t.ogg"
        );
        assert!(!a.contains(&"-vbr".into()) && !a.contains(&"-ac".into()));
        // Le chemin reste un seul argument (pas de shell).
        assert!(a.contains(&"in put é.opus".to_string()));
    }

    #[test]
    fn ffmpeg_args_full_and_remux() {
        let o = AudioOptions::from_raw(Some("64k"), Some(Vbr::Off), Some(10), Some(2)).unwrap();
        let a = args(AudioPlan::Reencode, &o).join(" ");
        assert!(a.contains("-b:a 64k -ac 2 -vbr off -compression_level 10 -application audio"));
        let r = args(AudioPlan::Remux, &o).join(" ");
        assert!(r.contains("-c:a copy") && !r.contains("libopus") && !r.contains("-b:a"));
        let o = AudioOptions::from_raw(Some("96500"), Some(Vbr::Constrained), None, None).unwrap();
        let a = args(AudioPlan::Reencode, &o).join(" ");
        assert!(a.contains("-b:a 96500 ") && a.contains("-vbr constrained"));
    }

    #[test]
    fn probe_parsing() {
        let j = r#"{"streams":[{"codec_name":"opus","channels":2}],
            "format":{"format_name":"ogg","bit_rate":"48000","duration":"10.0"}}"#;
        let i = parse_probe(j, 60_000).unwrap();
        assert_eq!(i, info("opus", "ogg", Some(48_000), Some(2)));
        // Débit absent partout : estimé via taille / durée.
        let j = r#"{"streams":[{"codec_name":"opus","channels":1}],
            "format":{"format_name":"ogg","duration":"10.0"}}"#;
        assert_eq!(parse_probe(j, 40_000).unwrap().bit_rate, Some(32_000));
        assert!(parse_probe(r#"{"streams":[],"format":{}}"#, 1).is_err());
        assert!(parse_probe("pas du json", 1).is_err());
    }
}
