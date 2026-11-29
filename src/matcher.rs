//! Recherche par expression régulière dans les noms (chemin relatif à SOURCE)
//! puis dans le contenu textuel (ligne par ligne) d'un fichier.

use crate::cli::SearchMode;
use regex::bytes::Regex;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path};

const SNIFF: usize = 8192;
/// Une ligne plus longue est découpée en morceaux de cette taille.
const MAX_LINE: u64 = 1024 * 1024;

pub struct FileMatch<'a> {
    path: &'a Path,
    /// Composants du chemin relatif à SOURCE (dossiers parents + nom du fichier).
    names: Vec<String>,
    mode: SearchMode,
    /// None = pas encore testé.
    binary: Option<bool>,
}

impl<'a> FileMatch<'a> {
    pub fn new(path: &'a Path, src: &Path, mode: SearchMode) -> Self {
        let rel = path.strip_prefix(src).unwrap_or(path);
        let names = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        Self {
            path,
            names,
            mode,
            binary: None,
        }
    }

    /// Ok(true) = correspondance, Ok(false) = aucune, Err = lecture impossible
    /// (ne jamais déplacer sur erreur).
    pub fn contains(&mut self, re: &Regex) -> Result<bool, String> {
        if self.mode != SearchMode::Content && self.names.iter().any(|n| re.is_match(n.as_bytes()))
        {
            return Ok(true);
        }
        if self.mode == SearchMode::Name {
            return Ok(false);
        }
        if self.binary.is_none() {
            self.binary = Some(
                sniff_binary(self.path).map_err(|e| format!("lecture (type de contenu) : {e}"))?,
            );
        }
        if self.binary == Some(true) {
            return Ok(false);
        }
        file_matches(self.path, re).map_err(|e| format!("lecture (contenu) : {e}"))
    }
}

fn sniff_binary(path: &Path) -> std::io::Result<bool> {
    let mut buf = vec![0u8; SNIFF];
    let n = File::open(path)?.read(&mut buf)?;
    Ok(buf[..n].contains(&0))
}

/// Teste la regexp ligne par ligne (`\n` / `\r\n` retirés).
fn file_matches(path: &Path, re: &Regex) -> std::io::Result<bool> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line: Vec<u8> = Vec::new();
    loop {
        line.clear();
        if (&mut reader).take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(false);
        }
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        if re.is_match(&line) {
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::bytes::RegexBuilder;
    use std::fs;
    use std::path::PathBuf;

    fn re(p: &str, ic: bool) -> Regex {
        RegexBuilder::new(p).case_insensitive(ic).build().unwrap()
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sortfiles-match-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn file(root: &Path, rel: &str, data: &[u8]) -> PathBuf {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }

    fn m(p: &Path, root: &Path, mode: SearchMode, pat: &str, ic: bool) -> bool {
        FileMatch::new(p, root, mode)
            .contains(&re(pat, ic))
            .unwrap()
    }

    #[test]
    fn name_content_case_binary() {
        let r = tmp("basic");
        let t = file(&r, "Report_COF2.txt", b"hello World\n");
        assert!(!m(&t, &r, SearchMode::Both, "cof2", false));
        assert!(m(&t, &r, SearchMode::Both, "COF2", false));
        assert!(m(&t, &r, SearchMode::Both, "World", false));
        assert!(!m(&t, &r, SearchMode::Both, "world", false));
        assert!(m(&t, &r, SearchMode::Both, "cof2", true));
        assert!(m(&t, &r, SearchMode::Both, "WORLD", true));
        assert!(!m(&t, &r, SearchMode::Name, "World", false));
        assert!(!m(&t, &r, SearchMode::Content, "COF2", false));
        let b = file(&r, "bin.dat", b"abc\0needle");
        assert!(!m(&b, &r, SearchMode::Both, "needle", false));
    }

    #[test]
    fn regex_features_and_anchors() {
        let r = tmp("regex");
        let f = file(&r, "facture_2024.pdf", b"x");
        assert!(m(&f, &r, SearchMode::Name, r"^facture_\d{4}\.pdf$", false));
        assert!(!m(&f, &r, SearchMode::Name, r"^facture_\d{3}\.pdf$", false));
        assert!(m(&f, &r, SearchMode::Name, "cof2|facture", false));
        assert!(m(&f, &r, SearchMode::Name, r"\.(png|pdf)$", false));
        assert!(!m(&f, &r, SearchMode::Name, "facturexpdf", false));
        assert!(!m(&f, &r, SearchMode::Name, r"facture\.pdf", false));
        assert!(m(&f, &r, SearchMode::Name, "FACTURE", true));
        assert!(m(&f, &r, SearchMode::Name, "É|facture", true));
    }

    #[test]
    fn directory_components_and_anchors() {
        let r = tmp("dirs");
        let f = file(&r, "cof2_dossier/sous/b.txt", b"rien");
        assert!(m(&f, &r, SearchMode::Both, "^cof2", false));
        assert!(m(&f, &r, SearchMode::Name, "^sous$", false));
        assert!(!m(&f, &r, SearchMode::Both, "COF2", false));
        assert!(m(&f, &r, SearchMode::Both, "COF2", true));
        assert!(!m(&f, &r, SearchMode::Content, "cof2", false));
        // Pas de correspondance à cheval sur un séparateur.
        assert!(!m(&f, &r, SearchMode::Both, "dossier/sous", false));
        // Le nom de SOURCE lui-même est exclu.
        let inner = r.join("cof2_dossier").join("sous");
        assert!(
            !FileMatch::new(&f, &inner, SearchMode::Name)
                .contains(&re("cof2", false))
                .unwrap()
        );
    }

    #[test]
    fn content_line_by_line() {
        let r = tmp("lines");
        let f = file(&r, "a.txt", b"first\r\nTODO: x\r\nlast");
        assert!(m(&f, &r, SearchMode::Content, "^TODO", false));
        assert!(m(&f, &r, SearchMode::Content, "x$", false));
        assert!(m(&f, &r, SearchMode::Content, "^last$", false));
        assert!(!m(&f, &r, SearchMode::Content, "^x", false));
        assert!(!m(&f, &r, SearchMode::Content, "first.*TODO", false));
        assert!(!m(&f, &r, SearchMode::Content, "todo", false));
        assert!(m(&f, &r, SearchMode::Content, "todo", true));
    }

    #[test]
    fn very_long_line_does_not_panic() {
        let r = tmp("long");
        let mut data = vec![b'a'; (MAX_LINE as usize) * 2 + 10];
        data.extend_from_slice(b"NEEDLE");
        let f = file(&r, "big.txt", &data);
        assert!(m(&f, &r, SearchMode::Content, "NEEDLE", false));
        assert!(!m(&f, &r, SearchMode::Content, "ZZZ", false));
    }
}
