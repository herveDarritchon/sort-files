//! Sortie des actions (stdout) : rendu texte ou JSON, niveaux de verbosité.
//! Les conflits et erreurs ne passent jamais par ici (ils vont sur stderr).

use crate::cli::{Config, Format, Kind, SearchMode};
use serde_json::{Value, json};
use std::path::Path;

/// Règle ayant décidé de la destination d'un fichier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    Rule { pattern: String, kind: Kind },
    Otherwise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Moved,
    Converted,
    DryRun,
    Unmatched,
}

pub struct Event<'a> {
    pub action: Action,
    pub source: &'a Path,
    pub target: Option<&'a Path>,
    pub rule: Option<&'a Applied>,
    /// Précision de la sortie texte, ex. `(-42%)`.
    pub note: Option<String>,
    /// La cible a reçu un suffixe (`--on-conflict rename`).
    pub renamed: bool,
    /// Une cible plus ancienne a été (ou serait) remplacée (`overwrite-older`).
    pub replaced: bool,
}

pub struct Output {
    format: Format,
    verbosity: u8,
    quiet: bool,
    hide_unmatched: bool,
    dashboard: bool,
    scope: SearchMode,
}

impl Output {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            format: cfg.format,
            verbosity: cfg.verbose,
            quiet: cfg.quiet,
            hide_unmatched: cfg.hide_unmatched,
            dashboard: cfg.dashboard,
            scope: cfg.mode,
        }
    }

    pub fn emit(&self, ev: &Event) {
        if let Some(line) = self.render(ev) {
            println!("{line}");
        }
    }

    /// `None` quand la ligne est masquée (dashboard, `--quiet`, non classés cachés).
    pub fn render(&self, ev: &Event) -> Option<String> {
        if self.dashboard || self.quiet {
            return None;
        }
        if ev.action == Action::Unmatched && self.hide_unmatched {
            return None;
        }
        Some(match self.format {
            Format::Json => json_line(ev),
            Format::Text => self.text_line(ev),
        })
    }

    fn text_line(&self, ev: &Event) -> String {
        let tag = match ev.action {
            Action::Moved => "[DEPLACE]",
            Action::Converted => "[CONVERTI]",
            Action::DryRun => "[DRY-RUN]",
            Action::Unmatched => "[NON CLASSE]",
        };
        let mut line = format!("{tag} {}", ev.source.display());
        if let Some(t) = ev.target {
            line.push_str(&format!(" -> {}", t.display()));
        }
        if let Some(n) = &ev.note {
            line.push(' ');
            line.push_str(n);
        }
        if ev.renamed {
            line.push_str(" (renommé)");
        }
        if ev.replaced {
            line.push_str(if ev.action == Action::DryRun {
                " (remplacerait une cible plus ancienne)"
            } else {
                " (remplacé)"
            });
        }
        if self.verbosity >= 1
            && let Some(rule) = ev.rule
        {
            line.push_str(&format!(" [règle : {}]", rule_text(rule)));
        }
        if self.verbosity >= 2 {
            match ev.rule {
                Some(Applied::Rule { .. }) => {
                    line.push_str(&format!(" [portée : {}]", scope_text(self.scope)));
                }
                None if ev.action == Action::Unmatched => {
                    line.push_str(" [aucune règle satisfaite]");
                }
                _ => {}
            }
        }
        line
    }
}

fn rule_text(rule: &Applied) -> String {
    match rule {
        Applied::Rule {
            pattern,
            kind: Kind::Yes,
        } => format!("--rule '{pattern}'"),
        Applied::Rule {
            pattern,
            kind: Kind::Not,
        } => format!("--rule-not '{pattern}'"),
        Applied::Otherwise => "--otherwise".to_string(),
    }
}

fn scope_text(mode: SearchMode) -> &'static str {
    match mode {
        SearchMode::Both => "nom et contenu",
        SearchMode::Name => "nom",
        SearchMode::Content => "contenu",
    }
}

fn json_line(ev: &Event) -> String {
    let (action, resultat) = match ev.action {
        Action::Moved => ("deplace", "ok"),
        Action::Converted => ("converti", "ok"),
        Action::DryRun => ("simule", "simule"),
        Action::Unmatched => ("non_classe", "non_classe"),
    };
    let regle: Value = match ev.rule {
        Some(Applied::Rule { pattern, kind }) => json!({
            "type": if *kind == Kind::Yes { "rule" } else { "rule-not" },
            "motif": pattern,
        }),
        Some(Applied::Otherwise) => json!({ "type": "otherwise" }),
        None => Value::Null,
    };
    let mut line = json!({
        "action": action,
        "source": ev.source.display().to_string(),
        "cible": ev.target.map(|t| t.display().to_string()),
        "regle": regle,
        "resultat": resultat,
    });
    if ev.renamed {
        line["renomme"] = Value::Bool(true);
    }
    if ev.replaced {
        line["remplace"] = Value::Bool(true);
    }
    line.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn out(format: Format, verbosity: u8, quiet: bool) -> Output {
        Output {
            format,
            verbosity,
            quiet,
            hide_unmatched: false,
            dashboard: false,
            scope: SearchMode::Both,
        }
    }

    fn rule() -> Applied {
        Applied::Rule {
            pattern: "fac".into(),
            kind: Kind::Yes,
        }
    }

    fn moved<'a>(s: &'a Path, t: &'a Path, r: &'a Applied) -> Event<'a> {
        Event {
            action: Action::Moved,
            source: s,
            target: Some(t),
            rule: Some(r),
            note: None,
            renamed: false,
            replaced: false,
        }
    }

    #[test]
    fn default_text_format_is_unchanged_and_verbose_appends() {
        let (s, t, r) = (PathBuf::from("/s/a"), PathBuf::from("/d/a"), rule());
        let ev = moved(&s, &t, &r);
        assert_eq!(
            out(Format::Text, 0, false).render(&ev).unwrap(),
            "[DEPLACE] /s/a -> /d/a"
        );
        assert_eq!(
            out(Format::Text, 1, false).render(&ev).unwrap(),
            "[DEPLACE] /s/a -> /d/a [règle : --rule 'fac']"
        );
        assert!(
            out(Format::Text, 2, false)
                .render(&ev)
                .unwrap()
                .ends_with("[portée : nom et contenu]")
        );
    }

    #[test]
    fn renamed_flag_in_text_and_json() {
        let (s, t, r) = (PathBuf::from("/s/a"), PathBuf::from("/d/a-1"), rule());
        let mut ev = moved(&s, &t, &r);
        ev.renamed = true;
        assert_eq!(
            out(Format::Text, 0, false).render(&ev).unwrap(),
            "[DEPLACE] /s/a -> /d/a-1 (renommé)"
        );
        let v: Value =
            serde_json::from_str(&out(Format::Json, 0, false).render(&ev).unwrap()).unwrap();
        assert_eq!(v["renomme"], true);
        ev.renamed = false;
        let v: Value =
            serde_json::from_str(&out(Format::Json, 0, false).render(&ev).unwrap()).unwrap();
        assert!(v.get("renomme").is_none());
    }

    #[test]
    fn replaced_flag_in_text_and_json() {
        let (s, t, r) = (PathBuf::from("/s/a"), PathBuf::from("/d/a"), rule());
        let mut ev = moved(&s, &t, &r);
        ev.replaced = true;
        assert_eq!(
            out(Format::Text, 0, false).render(&ev).unwrap(),
            "[DEPLACE] /s/a -> /d/a (remplacé)"
        );
        let v: Value =
            serde_json::from_str(&out(Format::Json, 0, false).render(&ev).unwrap()).unwrap();
        assert_eq!(v["remplace"], true);
        ev.replaced = false;
        let v: Value =
            serde_json::from_str(&out(Format::Json, 0, false).render(&ev).unwrap()).unwrap();
        assert!(v.get("remplace").is_none());
    }

    #[test]
    fn quiet_and_hidden_unmatched_suppress_lines() {
        let (s, t, r) = (PathBuf::from("/s/a"), PathBuf::from("/d/a"), rule());
        assert!(
            out(Format::Text, 0, true)
                .render(&moved(&s, &t, &r))
                .is_none()
        );
        let un = Event {
            action: Action::Unmatched,
            source: &s,
            target: None,
            rule: None,
            note: None,
            renamed: false,
            replaced: false,
        };
        let mut o = out(Format::Text, 2, false);
        assert!(
            o.render(&un)
                .unwrap()
                .ends_with("[aucune règle satisfaite]")
        );
        o.hide_unmatched = true;
        assert!(o.render(&un).is_none());
    }

    #[test]
    fn json_is_one_valid_line_with_escaped_paths() {
        let (s, t) = (PathBuf::from("/s/a \"b\"\\c"), PathBuf::from("/d/x"));
        let not = Applied::Rule {
            pattern: "x".into(),
            kind: Kind::Not,
        };
        let line = out(Format::Json, 0, false)
            .render(&moved(&s, &t, &not))
            .unwrap();
        assert!(!line.contains('\n'));
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["action"], "deplace");
        assert_eq!(v["source"], "/s/a \"b\"\\c");
        assert_eq!(v["cible"], "/d/x");
        assert_eq!(v["regle"]["type"], "rule-not");
        assert_eq!(v["resultat"], "ok");
        let un = Event {
            action: Action::Unmatched,
            source: &s,
            target: None,
            rule: None,
            note: None,
            renamed: false,
            replaced: false,
        };
        let v: Value =
            serde_json::from_str(&out(Format::Json, 0, false).render(&un).unwrap()).unwrap();
        assert!(v["cible"].is_null() && v["regle"].is_null());
        assert_eq!(v["resultat"], "non_classe");
    }
}
