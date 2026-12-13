//! Journal d'exécution (`--journal`) : une ligne JSON par opération réussie.
//!
//! Chaque ligne est écrite et synchronisée juste après l'opération, de sorte
//! qu'une interruption laisse un journal valide (sans ligne `fin`).

use crate::cli::{Config, OnConflict};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: u32 = 1;

/// Ancienne cible sauvegardée avant un remplacement (`overwrite-older`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    pub size: u64,
    pub hash: String,
}

/// Une opération réussie, assez détaillée pour être inversée.
pub struct Operation<'a> {
    pub converted: bool,
    pub source: &'a Path,
    pub target: &'a Path,
    pub size_source: u64,
    pub size_target: u64,
    pub hash_source: String,
    pub hash_target: String,
    pub renamed: bool,
    /// Conversion qui a laissé l'original en place (`--keep-originals`).
    pub original_kept: bool,
    /// Ancienne cible remplacée, sauvegardée (`--on-conflict overwrite-older`).
    pub replaced: Option<&'a Backup>,
}

impl Operation<'_> {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "type": "operation",
            "operation": if self.converted { "converti" } else { "deplace" },
            "resultat": "ok",
            "source": self.source.display().to_string(),
            "cible": self.target.display().to_string(),
            "taille_source": self.size_source,
            "taille_cible": self.size_target,
            "empreinte_source": self.hash_source,
            "empreinte_cible": self.hash_target,
            "renomme": self.renamed,
            "original_conserve": self.converted && self.original_kept,
            // Une conversion qui supprime l'original est irréversible.
            "reversible": !self.converted || self.original_kept,
        });
        if let Some(b) = self.replaced {
            v["remplace"] = json!({
                "sauvegarde": b.path.display().to_string(),
                "taille": b.size,
                "empreinte": b.hash,
            });
        }
        v
    }
}

pub struct Journal {
    file: File,
    pub path: PathBuf,
}

impl Journal {
    /// Crée le journal sans jamais écraser un fichier existant.
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        Ok(Self {
            file: opts.open(path)?,
            path: path.to_path_buf(),
        })
    }

    fn write_line(&mut self, value: &Value) -> io::Result<()> {
        let mut line = serde_json::to_string(value)?;
        line.push('\n');
        // Un seul write : une ligne est écrite entière ou pas du tout.
        self.file.write_all(line.as_bytes())?;
        self.file.flush()?;
        self.file.sync_data()
    }

    pub fn header(&mut self, cfg: &Config, src: &Path, root: &Path) -> io::Result<()> {
        self.write_line(&json!({
            "type": "debut",
            "version": VERSION,
            "horodatage": iso_timestamp(now_secs()),
            "outil_version": env!("CARGO_PKG_VERSION"),
            "source": src.display().to_string(),
            "destination": root.display().to_string(),
            "compression": cfg.compress,
            "audio": cfg.compress.then(|| json!({
                "codec": "opus", "conteneur": "ogg",
                "debit_bps": cfg.audio.bitrate_bps,
                "vbr": cfg.audio.vbr.map(|v| v.as_str()),
                "niveau_compression": cfg.audio.compression_level,
                "canaux": cfg.audio.channels,
            })),
            "on_conflict": match cfg.on_conflict {
                OnConflict::Skip => "skip",
                OnConflict::Rename => "rename",
                OnConflict::OverwriteOlder => "overwrite-older",
            },
        }))
    }

    pub fn record(&mut self, op: &Operation) -> io::Result<()> {
        self.write_line(&op.to_json())
    }

    pub fn finish(&mut self, totals: Value) -> io::Result<()> {
        self.write_line(&json!({
            "type": "fin",
            "horodatage": iso_timestamp(now_secs()),
            "totaux": totals,
        }))
    }
}

/// Empreinte SHA-256 (hexadécimal), calculée en flux.
pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Dossier par défaut : `$XDG_STATE_HOME/sort-files/journals`, sinon
/// `$HOME/.local/state/sort-files/journals`.
pub fn default_dir(xdg_state: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    let base = match xdg_state.filter(|s| !s.is_empty()) {
        Some(x) => PathBuf::from(x),
        None => Path::new(home.filter(|s| !s.is_empty())?).join(".local/state"),
    };
    Some(base.join("sort-files").join("journals"))
}

/// `sortfiles-AAAAMMJJ-HHMMSS-<pid>.jsonl`
pub fn file_name(secs: u64, pid: u32) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("sortfiles-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}-{pid}.jsonl")
}

pub fn default_path(secs: u64, pid: u32) -> Option<PathBuf> {
    let dir = default_dir(
        std::env::var("XDG_STATE_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )?;
    Some(dir.join(file_name(secs, pid)))
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn iso_timestamp(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Secondes depuis l'époque Unix -> (année, mois, jour, h, min, s) en UTC.
fn civil(secs: u64) -> (u64, u64, u64, u64, u64, u64) {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // Algorithme « civil from days » (H. Hinnant), époque décalée au 0000-03-01.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    (y, m, d, rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// Opération relue depuis un journal (côté `undo`).
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub converted: bool,
    pub source: PathBuf,
    pub target: PathBuf,
    pub hash_target: String,
    pub hash_source: String,
    /// Conversion dont l'original a été conservé (annulable en retirant la cible).
    pub original_kept: bool,
    /// Ancienne cible sauvegardée lors d'un remplacement.
    pub backup: Option<Backup>,
}

/// Relit les opérations d'un journal. Une dernière ligne invalide (coupure
/// brutale) est ignorée ; toute autre anomalie est une erreur.
pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .collect();
    let Some(last) = lines.len().checked_sub(1) else {
        return Err("Journal vide.".into());
    };
    let mut entries = Vec::new();
    for (pos, (n, line)) in lines.iter().enumerate() {
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) if pos == last && pos > 0 => break,
            Err(e) => return Err(format!("Journal invalide (ligne {}) : {e}", n + 1)),
        };
        let kind = v["type"].as_str().unwrap_or("");
        if pos == 0 {
            if kind != "debut" {
                return Err("Journal invalide : ligne `debut` absente.".into());
            }
            if v["version"] != VERSION {
                return Err(format!(
                    "Version de journal non prise en charge : {}",
                    v["version"]
                ));
            }
            continue;
        }
        match kind {
            "operation" => {
                let field = |k: &str| {
                    v[k].as_str().map(str::to_string).ok_or_else(|| {
                        format!("Journal invalide (ligne {}) : champ `{k}` manquant.", n + 1)
                    })
                };
                entries.push(Entry {
                    converted: field("operation")? == "converti",
                    source: PathBuf::from(field("source")?),
                    target: PathBuf::from(field("cible")?),
                    hash_target: field("empreinte_cible")?,
                    hash_source: v["empreinte_source"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    original_kept: v["original_conserve"].as_bool().unwrap_or(false),
                    backup: v["remplace"]["sauvegarde"].as_str().map(|p| Backup {
                        path: PathBuf::from(p),
                        size: v["remplace"]["taille"].as_u64().unwrap_or(0),
                        hash: v["remplace"]["empreinte"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    }),
                });
            }
            "fin" => {}
            other => {
                return Err(format!(
                    "Journal invalide (ligne {}) : type `{other}` inconnu.",
                    n + 1
                ));
            }
        }
    }
    Ok(entries)
}

/// `SOURCE` de la ligne `debut` (racine jamais élaguée par `clean`).
pub fn parse_source(text: &str) -> Option<PathBuf> {
    let first = text.lines().find(|l| !l.trim().is_empty())?;
    let v: Value = serde_json::from_str(first).ok()?;
    v["source"].as_str().map(PathBuf::from)
}

/// Journal le plus récent d'un dossier (date de modification, puis nom).
pub fn latest_in(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("sortfiles-") && n.ends_with(".jsonl") && e.path().is_file()
        })
        .filter_map(|e| {
            let m = e.metadata().ok()?.modified().ok()?;
            Some((m, e.file_name(), e.path()))
        })
        .max_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)))
        .map(|(_, _, p)| p)
}

/// Dossier des journaux par défaut selon l'environnement.
pub fn env_default_dir() -> Option<PathBuf> {
    default_dir(
        std::env::var("XDG_STATE_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
}

/// Crée le dossier du journal par défaut (le chemin explicite exige un parent existant).
pub fn ensure_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => fs::create_dir_all(p),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("sortfiles-journal-{}-{name}", std::process::id()));
        let _ = fs::remove_file(&p);
        p
    }

    #[test]
    fn sha256_known_vector() {
        let p = tmp("hash.txt");
        fs::write(&p, b"abc").unwrap();
        assert_eq!(
            hash_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn civil_dates() {
        assert_eq!(iso_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_timestamp(951_782_400), "2000-02-29T00:00:00Z"); // bissextile
        assert_eq!(iso_timestamp(1_795_910_400), "2026-11-29T00:00:00Z");
        assert_eq!(
            file_name(1_795_910_461, 42),
            "sortfiles-20261129-000101-42.jsonl"
        );
    }

    #[test]
    fn default_dir_prefers_xdg() {
        assert_eq!(
            default_dir(Some("/x"), Some("/h")),
            Some(PathBuf::from("/x/sort-files/journals"))
        );
        assert_eq!(
            default_dir(None, Some("/h")),
            Some(PathBuf::from("/h/.local/state/sort-files/journals"))
        );
        assert_eq!(default_dir(Some(""), None), None);
    }

    #[test]
    fn lines_are_durable_without_finish_and_no_clobber() {
        let p = tmp("j.jsonl");
        let mut j = Journal::create(&p).unwrap();
        let op = Operation {
            converted: false,
            source: Path::new("/s/a"),
            target: Path::new("/d/a"),
            size_source: 1,
            size_target: 1,
            hash_source: "h".into(),
            hash_target: "h".into(),
            renamed: false,
            original_kept: false,
            replaced: None,
        };
        j.record(&op).unwrap();
        // Lecture sans fin ni drop : l'opération est déjà présente.
        let text = fs::read_to_string(&p).unwrap();
        let v: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(v["operation"], "deplace");
        assert_eq!(v["reversible"], true);
        assert!(Journal::create(&p).is_err());
        let _ = fs::remove_file(&p);
    }

    fn sample(extra: &str) -> String {
        format!(
            "{}\n{}\n{extra}",
            r#"{"type":"debut","version":1}"#,
            r#"{"type":"operation","operation":"deplace","source":"/s/a","cible":"/d/a","empreinte_cible":"h"}"#
        )
    }

    #[test]
    fn parse_reads_operations_and_tolerates_truncated_tail() {
        let e = parse(&sample(r#"{"type":"fin","totaux":{}}"#)).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].source, PathBuf::from("/s/a"));
        assert!(!e[0].converted);
        assert_eq!(parse(&sample(r#"{"type":"oper"#)).unwrap().len(), 1);
    }

    #[test]
    fn replaced_backup_roundtrip_and_default_none() {
        let b = Backup {
            path: PathBuf::from("/j.backups/000001-a"),
            size: 3,
            hash: "h".into(),
        };
        let op = Operation {
            converted: false,
            source: Path::new("/s/a"),
            target: Path::new("/d/a"),
            size_source: 1,
            size_target: 1,
            hash_source: "x".into(),
            hash_target: "x".into(),
            renamed: false,
            original_kept: false,
            replaced: Some(&b),
        };
        let line = op.to_json().to_string();
        let text = format!("{}\n{line}", r#"{"type":"debut","version":1}"#);
        assert_eq!(parse(&text).unwrap()[0].backup, Some(b));
        assert_eq!(parse(&sample("")).unwrap()[0].backup, None);
    }

    #[test]
    fn parse_source_reads_header() {
        let t = r#"{"type":"debut","version":1,"source":"/s"}"#;
        assert_eq!(parse_source(t), Some(PathBuf::from("/s")));
        assert_eq!(parse_source("{bad"), None);
    }

    #[test]
    fn parse_rejects_bad_journals() {
        assert!(parse("").is_err());
        assert!(parse(r#"{"type":"debut","version":2}"#).is_err());
        assert!(parse(r#"{"type":"operation"}"#).is_err());
        let mid = format!(
            "{}\n{{bad\n{}",
            r#"{"type":"debut","version":1}"#, r#"{"type":"fin"}"#
        );
        assert!(parse(&mid).is_err());
        assert!(parse(&sample(r#"{"type":"zzz"}"#)).is_err());
    }

    #[test]
    fn latest_in_picks_most_recent() {
        let d = std::env::temp_dir().join(format!("sortfiles-latest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        assert_eq!(latest_in(&d), None);
        fs::write(d.join("sortfiles-1.jsonl"), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(d.join("sortfiles-0.jsonl"), "").unwrap();
        fs::write(d.join("autre.txt"), "").unwrap();
        assert_eq!(latest_in(&d), Some(d.join("sortfiles-0.jsonl")));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn conversion_is_not_reversible() {
        let op = Operation {
            converted: true,
            source: Path::new("/s/a.png"),
            target: Path::new("/d/a.webp"),
            size_source: 10,
            size_target: 4,
            hash_source: "a".into(),
            hash_target: "b".into(),
            renamed: true,
            original_kept: false,
            replaced: None,
        };
        let v = op.to_json();
        assert_eq!(v["operation"], "converti");
        assert_eq!(v["reversible"], false);
        assert_eq!(v["renomme"], true);
        assert_eq!(v["original_conserve"], false);
        let kept = Operation {
            original_kept: true,
            ..op
        };
        let v = kept.to_json();
        assert_eq!(v["reversible"], true);
        assert_eq!(v["original_conserve"], true);
    }

    #[test]
    fn parse_reads_original_kept_with_default_false() {
        let kept = format!(
            "{}\n{}",
            r#"{"type":"debut","version":1}"#,
            r#"{"type":"operation","operation":"converti","source":"/s/a.png","cible":"/d/a.webp","empreinte_source":"s","empreinte_cible":"t","original_conserve":true}"#
        );
        let e = parse(&kept).unwrap();
        assert!(e[0].converted && e[0].original_kept);
        assert_eq!(e[0].hash_source, "s");
        assert!(!parse(&sample("")).unwrap()[0].original_kept);
    }
}
