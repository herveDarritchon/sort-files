//! Recherche littérale dans le nom puis dans le contenu textuel d'un fichier.

use crate::cli::SearchMode;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};

const SNIFF: usize = 8192;
const CHUNK: usize = 64 * 1024;

pub struct FileMatch<'a> {
    path: &'a Path,
    /// Composants du chemin relatif à SOURCE (dossiers parents + nom du fichier).
    names: Vec<String>,
    mode: SearchMode,
    ignore_case: bool,
    /// None = pas encore testé.
    binary: Option<bool>,
}

impl<'a> FileMatch<'a> {
    pub fn new(path: &'a Path, src: &Path, mode: SearchMode, ignore_case: bool) -> Self {
        let rel = path.strip_prefix(src).unwrap_or(path);
        let names = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
                _ => None,
            })
            .map(|n| if ignore_case { n.to_lowercase() } else { n })
            .collect();
        Self {
            path,
            names,
            mode,
            ignore_case,
            binary: None,
        }
    }

    /// Ok(true) = présent, Ok(false) = absent, Err = lecture impossible
    /// (ne jamais déplacer sur erreur).
    pub fn contains(&mut self, needle: &str) -> Result<bool, String> {
        let needle = if self.ignore_case {
            needle.to_lowercase()
        } else {
            needle.to_string()
        };
        if self.mode != SearchMode::Content && self.names.iter().any(|n| n.contains(&needle)) {
            return Ok(true);
        }
        if self.mode == SearchMode::Name {
            return Ok(false);
        }
        if self.binary.is_none() {
            self.binary = Some(
                sniff_binary(self.path)
                    .map_err(|e| format!("lecture (type de contenu) : {e}"))?,
            );
        }
        if self.binary == Some(true) {
            return Ok(false);
        }
        file_contains(self.path, needle.as_bytes(), self.ignore_case)
            .map_err(|e| format!("lecture (contenu) : {e}"))
    }
}

fn sniff_binary(path: &Path) -> std::io::Result<bool> {
    let mut buf = vec![0u8; SNIFF];
    let n = File::open(path)?.read(&mut buf)?;
    Ok(buf[..n].contains(&0))
}

fn file_contains(path: &Path, needle: &[u8], ignore_case: bool) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    let keep = needle.len().saturating_sub(1);
    let mut buf: Vec<u8> = Vec::with_capacity(CHUNK + keep);
    let mut chunk = vec![0u8; CHUNK];
    let needle: Vec<u8> = if ignore_case {
        needle.to_ascii_lowercase()
    } else {
        needle.to_vec()
    };
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            return Ok(false);
        }
        let start = buf.len();
        buf.extend_from_slice(&chunk[..n]);
        if ignore_case {
            buf[start..].make_ascii_lowercase();
        }
        if buf.windows(needle.len()).any(|w| w == needle.as_slice()) {
            return Ok(true);
        }
        if buf.len() > keep {
            buf.drain(..buf.len() - keep);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(name: &str, data: &[u8]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sortfiles-match-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        fs::write(&p, data).unwrap();
        p
    }

    #[test]
    fn name_content_case_binary() {
        let t = file("Report_COF2.txt", b"hello World\n");
        let src = t.parent().unwrap().to_path_buf();
        let mut m = FileMatch::new(&t, &src, SearchMode::Both, false);
        assert!(!m.contains("cof2").unwrap());
        assert!(m.contains("COF2").unwrap());
        assert!(m.contains("World").unwrap());
        assert!(!m.contains("world").unwrap());
        let mut m = FileMatch::new(&t, &src, SearchMode::Both, true);
        assert!(m.contains("cof2").unwrap());
        assert!(m.contains("WORLD").unwrap());
        let mut m = FileMatch::new(&t, &src, SearchMode::Name, false);
        assert!(!m.contains("World").unwrap());
        let mut m = FileMatch::new(&t, &src, SearchMode::Content, false);
        assert!(!m.contains("COF2").unwrap());

        let b = file("bin.dat", b"abc\0needle");
        let mut m = FileMatch::new(&b, &src, SearchMode::Both, false);
        assert!(!m.contains("needle").unwrap());
    }

    #[test]
    fn directory_name_applies_to_files() {
        let root = std::env::temp_dir().join(format!("sortfiles-dir-{}", std::process::id()));
        let sub = root.join("cof2_dossier").join("sous");
        fs::create_dir_all(&sub).unwrap();
        let f = sub.join("b.txt");
        fs::write(&f, b"rien").unwrap();
        let m = |mode, ic| FileMatch::new(&f, &root, mode, ic);
        assert!(m(SearchMode::Both, false).contains("cof2").unwrap());
        assert!(m(SearchMode::Name, false).contains("sous").unwrap());
        assert!(!m(SearchMode::Both, false).contains("COF2").unwrap());
        assert!(m(SearchMode::Both, true).contains("COF2").unwrap());
        assert!(!m(SearchMode::Content, false).contains("cof2").unwrap());
        // Pas de correspondance à cheval sur un séparateur.
        assert!(!m(SearchMode::Both, false).contains("dossier/sous").unwrap());
        // Le nom de SOURCE lui-même est exclu.
        let inner = root.join("cof2_dossier");
        assert!(!FileMatch::new(&f, &inner.join("sous"), SearchMode::Name, false)
            .contains("cof2").unwrap());
    }

    #[test]
    fn needle_across_chunk_boundary() {
        let mut data = vec![b'a'; CHUNK - 2];
        data.extend_from_slice(b"XYZW");
        let p = file("big.txt", &data);
        assert!(file_contains(&p, b"XYZW", false).unwrap());
        assert!(!file_contains(&p, b"XYWZ", false).unwrap());
    }
}
