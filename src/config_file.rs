//! Lecture d'un fichier de configuration JSON (`--config`) vers des `RawOptions`.

use crate::cli::{CleanConfig, Format, Kind, OnConflict, RawOptions, Rule, UndoConfig, text};
use serde_json::{Map, Value};

const KEYS: [&str; 21] = [
    "command",
    "source",
    "destination",
    "rules",
    "otherwise",
    "dry_run",
    "ignore_case",
    "name_only",
    "content_only",
    "flat",
    "exclude",
    "compress",
    "keep_originals",
    "on_conflict",
    "report",
    "journal",
    "verbose",
    "quiet",
    "format",
    "hide_unmatched",
    "dashboard",
];
const JOURNAL_COMMAND_KEYS: [&str; 5] = ["command", "journal", "dry_run", "format", "quiet"];
const RULE_KEYS: [&str; 3] = ["pattern", "folder", "type"];

/// Contenu d'un fichier `--config` : un tri, l'annulation d'un tri, ou le nettoyage des originaux.
#[derive(Debug)]
pub enum ConfigFile {
    Sort(RawOptions),
    Undo(UndoConfig),
    Clean(CleanConfig),
}

pub fn load(path: &str) -> Result<ConfigFile, String> {
    let content = std::fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("Fichier de configuration introuvable : {path}")
        } else {
            format!("Fichier de configuration illisible « {path} » : {e}")
        }
    })?;
    parse(&content).map_err(|e| format!("Configuration « {path} » : {e}"))
}

fn parse(content: &str) -> Result<ConfigFile, String> {
    let value: Value = serde_json::from_str(content).map_err(|e| format!("JSON invalide : {e}"))?;
    let Value::Object(obj) = value else {
        return Err("l'objet JSON racine est attendu.".into());
    };
    check_keys(&obj, &KEYS, "")?;
    match opt_text(&obj, "command")?.as_deref() {
        None | Some("sort") => parse_sort(&obj).map(ConfigFile::Sort),
        Some("undo") => parse_journal_command(&obj, "undo").map(ConfigFile::Undo),
        Some("clean") => parse_journal_command(&obj, "clean").map(ConfigFile::Clean),
        Some(other) => Err(format!(
            "« command » invalide « {other} » (attendu : sort, undo ou clean)."
        )),
    }
}

/// `undo` et `clean` partagent les mêmes clés ; `name` sert aux messages d'erreur.
fn parse_journal_command(obj: &Map<String, Value>, name: &str) -> Result<UndoConfig, String> {
    if let Some(k) = obj
        .keys()
        .find(|k| !JOURNAL_COMMAND_KEYS.contains(&k.as_str()))
    {
        return Err(format!(
            "« {k} » n'est pas utilisable avec command « {name} » (clés admises : {}).",
            JOURNAL_COMMAND_KEYS[1..].join(", ")
        ));
    }
    Ok(UndoConfig {
        journal: opt_text(obj, "journal")?,
        dry_run: bool_field(obj, "dry_run")?,
        format: format_field(obj)?,
        quiet: bool_field(obj, "quiet")?,
    })
}

fn format_field(obj: &Map<String, Value>) -> Result<Format, String> {
    match opt_text(obj, "format")?.as_deref() {
        None | Some("text") => Ok(Format::Text),
        Some("json") => Ok(Format::Json),
        Some(other) => Err(format!(
            "« format » invalide « {other} » (attendu : text ou json)."
        )),
    }
}

fn parse_sort(obj: &Map<String, Value>) -> Result<RawOptions, String> {
    let mut raw = RawOptions {
        source: opt_text(obj, "source")?,
        destination: opt_text(obj, "destination")?,
        otherwise: opt_text(obj, "otherwise")?,
        ..RawOptions::default()
    };
    raw.dry_run = bool_field(obj, "dry_run")?;
    raw.ignore_case = bool_field(obj, "ignore_case")?;
    raw.name_only = bool_field(obj, "name_only")?;
    raw.content_only = bool_field(obj, "content_only")?;
    raw.flat = bool_field(obj, "flat")?;
    raw.compress = bool_field(obj, "compress")?;
    raw.keep_originals = bool_field(obj, "keep_originals")?;
    raw.on_conflict = match opt_text(obj, "on_conflict")?.as_deref() {
        None | Some("skip") => OnConflict::Skip,
        Some("rename") => OnConflict::Rename,
        Some("overwrite-older") => OnConflict::OverwriteOlder,
        Some(other) => {
            return Err(format!(
                "« on_conflict » invalide « {other} » (attendu : skip, rename ou overwrite-older)."
            ));
        }
    };
    raw.verbose = verbose_field(obj)?;
    raw.quiet = bool_field(obj, "quiet")?;
    raw.hide_unmatched = bool_field(obj, "hide_unmatched")?;
    raw.dashboard = bool_field(obj, "dashboard")?;
    raw.format = format_field(obj)?;
    raw.report = opt_text(obj, "report")?;
    raw.journal = opt_text(obj, "journal")?;
    if let Some(v) = obj.get("exclude") {
        let items = v
            .as_array()
            .ok_or("« exclude » doit être un tableau de motifs (chaînes).")?;
        for (i, item) in items.iter().enumerate() {
            let n = i + 1;
            let s = item
                .as_str()
                .ok_or_else(|| format!("« exclude[{n}] » doit être une chaîne de caractères."))?;
            raw.exclude
                .push(text(s).map_err(|e| format!("« exclude[{n}] » : {e}"))?);
        }
    }
    if let Some(v) = obj.get("rules") {
        let items = v
            .as_array()
            .ok_or("« rules » doit être un tableau de règles.")?;
        for (i, item) in items.iter().enumerate() {
            raw.rules.push(rule(i + 1, item)?);
        }
    }
    Ok(raw)
}

fn check_keys(obj: &Map<String, Value>, allowed: &[&str], ctx: &str) -> Result<(), String> {
    match obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "clé inconnue « {ctx}{k} » (clés prises en charge : {}).",
            allowed.join(", ")
        )),
        None => Ok(()),
    }
}

fn bool_field(obj: &Map<String, Value>, key: &str) -> Result<bool, String> {
    match obj.get(key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("« {key} » doit être un booléen (true ou false).")),
    }
}

fn verbose_field(obj: &Map<String, Value>) -> Result<u8, String> {
    match obj.get("verbose") {
        None => Ok(0),
        Some(v) => v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| "« verbose » doit être un entier entre 0 et 255.".to_string()),
    }
}

fn str_field(obj: &Map<String, Value>, key: &str, ctx: &str) -> Result<Option<String>, String> {
    let Some(v) = obj.get(key) else {
        return Ok(None);
    };
    let s = v
        .as_str()
        .ok_or_else(|| format!("« {ctx}{key} » doit être une chaîne de caractères."))?;
    text(s)
        .map(Some)
        .map_err(|e| format!("« {ctx}{key} » : {e}"))
}

fn opt_text(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    str_field(obj, key, "")
}

fn rule(n: usize, item: &Value) -> Result<Rule, String> {
    let ctx = format!("rules[{n}].");
    let Value::Object(obj) = item else {
        return Err(format!("« rules[{n}] » doit être un objet."));
    };
    check_keys(obj, &RULE_KEYS, &ctx)?;
    let field = |key: &str| {
        str_field(obj, key, &ctx)?.ok_or_else(|| format!("« {ctx}{key} » est obligatoire."))
    };
    let pattern = field("pattern")?;
    let folder = field("folder")?;
    let kind = match str_field(obj, "type", &ctx)?.as_deref() {
        None | Some("rule") => Kind::Yes,
        Some("rule-not") => Kind::Not,
        Some(other) => {
            return Err(format!(
                "« {ctx}type » invalide « {other} » (attendu : rule ou rule-not)."
            ));
        }
    };
    Ok(Rule {
        pattern,
        folder,
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tri attendu : renvoie les `RawOptions` (les tests d'`undo` appellent `super::parse`).
    fn parse(json: &str) -> Result<RawOptions, String> {
        match super::parse(json)? {
            ConfigFile::Sort(raw) => Ok(raw),
            _ => Err("commande inattendue".into()),
        }
    }

    fn err(json: &str) -> String {
        super::parse(json).unwrap_err()
    }

    fn undo(json: &str) -> UndoConfig {
        match super::parse(json).unwrap() {
            ConfigFile::Undo(u) => u,
            other => panic!("undo attendu : {other:?}"),
        }
    }

    fn clean(json: &str) -> CleanConfig {
        match super::parse(json).unwrap() {
            ConfigFile::Clean(c) => c,
            other => panic!("clean attendu : {other:?}"),
        }
    }

    #[test]
    fn minimal_and_full() {
        let r = parse(r#"{"source":"s","otherwise":"z"}"#).unwrap();
        assert_eq!(r.source.as_deref(), Some("s"));
        assert!(r.rules.is_empty() && !r.dry_run);
        let r = parse(
            r#"{"source":"s","destination":"d","otherwise":"z","dry_run":true,
                "rules":[{"pattern":"a","folder":"A"},
                         {"pattern":"b","folder":"B","type":"rule-not"},
                         {"pattern":"c","folder":"C","type":"rule"}]}"#,
        )
        .unwrap();
        assert!(r.dry_run);
        assert_eq!(r.destination.as_deref(), Some("d"));
        let pats: Vec<_> = r
            .rules
            .iter()
            .map(|x| (x.pattern.as_str(), x.kind))
            .collect();
        assert_eq!(pats, [("a", Kind::Yes), ("b", Kind::Not), ("c", Kind::Yes)]);
    }

    #[test]
    fn matching_options() {
        let r = parse(r#"{"source":"s"}"#).unwrap();
        assert!(!r.ignore_case && !r.name_only && !r.content_only && !r.flat);
        assert!(r.exclude.is_empty());
        let r = parse(
            r#"{"ignore_case":true,"name_only":true,"flat":true,"exclude":["^a$","\\.tmp$"]}"#,
        )
        .unwrap();
        assert!(r.ignore_case && r.name_only && r.flat && !r.content_only);
        assert_eq!(r.exclude, ["^a$", r"\.tmp$"]);
        assert!(parse(r#"{"content_only":true}"#).unwrap().content_only);
    }

    #[test]
    fn matching_options_errors() {
        for key in ["ignore_case", "name_only", "content_only", "flat"] {
            assert!(
                err(&format!(r#"{{"{key}":"oui"}}"#))
                    .contains(&format!("« {key} » doit être un booléen"))
            );
        }
        assert!(err(r#"{"exclude":"a"}"#).contains("« exclude » doit être un tableau"));
        assert!(err(r#"{"exclude":[1]}"#).contains("« exclude[1] » doit être une chaîne"));
        assert!(err(r#"{"exclude":["a",""]}"#).contains("« exclude[2] » : "));
        assert!(err(r#"{"exclude":["a\nb"]}"#).contains("multilignes"));
    }

    #[test]
    fn conversion_options() {
        let r = parse(r#"{"source":"s"}"#).unwrap();
        assert!(!r.compress && !r.keep_originals);
        let r = parse(r#"{"compress":true,"keep_originals":true}"#).unwrap();
        assert!(r.compress && r.keep_originals);
        for key in ["compress", "keep_originals"] {
            assert!(
                err(&format!(r#"{{"{key}":"oui"}}"#))
                    .contains(&format!("« {key} » doit être un booléen"))
            );
        }
    }

    #[test]
    fn on_conflict_option() {
        assert_eq!(
            parse(r#"{"source":"s"}"#).unwrap().on_conflict,
            OnConflict::Skip
        );
        for (v, want) in [
            ("skip", OnConflict::Skip),
            ("rename", OnConflict::Rename),
            ("overwrite-older", OnConflict::OverwriteOlder),
        ] {
            let r = parse(&format!(r#"{{"on_conflict":"{v}"}}"#)).unwrap();
            assert_eq!(r.on_conflict, want);
        }
        for bad in ["Skip", "overwrite"] {
            let e = err(&format!(r#"{{"on_conflict":"{bad}"}}"#));
            assert!(
                e.contains(&format!("« on_conflict » invalide « {bad} »")),
                "{e}"
            );
            assert!(e.contains("skip, rename ou overwrite-older"), "{e}");
        }
        assert!(err(r#"{"on_conflict":3}"#).contains("« on_conflict » doit être une chaîne"));
    }

    #[test]
    fn report_and_journal() {
        let r = parse(r#"{"source":"s"}"#).unwrap();
        assert!(r.report.is_none() && r.journal.is_none());
        let r = parse(r#"{"report":"r.json","journal":"j.jsonl"}"#).unwrap();
        assert_eq!(r.report.as_deref(), Some("r.json"));
        assert_eq!(r.journal.as_deref(), Some("j.jsonl"));
        for key in ["report", "journal"] {
            assert!(
                err(&format!(r#"{{"{key}":3}}"#))
                    .contains(&format!("« {key} » doit être une chaîne"))
            );
            assert!(
                err(&format!(r#"{{"{key}":""}}"#))
                    .contains(&format!("« {key} » : La chaîne ne doit pas être vide."))
            );
            assert!(err(&format!(r#"{{"{key}":"a\nb"}}"#)).contains("multilignes"));
        }
    }

    #[test]
    fn display_options() {
        let r = parse(r#"{"source":"s"}"#).unwrap();
        assert_eq!(r.verbose, 0);
        assert!(!r.quiet && !r.hide_unmatched && !r.dashboard);
        assert_eq!(r.format, Format::Text);
        let r = parse(
            r#"{"verbose":2,"quiet":true,"hide_unmatched":true,"dashboard":true,"format":"json"}"#,
        )
        .unwrap();
        assert_eq!(r.verbose, 2);
        assert!(r.quiet && r.hide_unmatched && r.dashboard);
        assert_eq!(r.format, Format::Json);
        assert_eq!(parse(r#"{"format":"text"}"#).unwrap().format, Format::Text);
    }

    #[test]
    fn display_options_errors() {
        for bad in ["-1", "1.5", "256", r#""1""#, "true"] {
            assert!(
                err(&format!(r#"{{"verbose":{bad}}}"#))
                    .contains("« verbose » doit être un entier entre 0 et 255."),
                "{bad}"
            );
        }
        for key in ["quiet", "hide_unmatched", "dashboard"] {
            assert!(
                err(&format!(r#"{{"{key}":"oui"}}"#))
                    .contains(&format!("« {key} » doit être un booléen"))
            );
        }
        for bad in ["yaml", "JSON"] {
            let e = err(&format!(r#"{{"format":"{bad}"}}"#));
            assert!(e.contains(&format!("« format » invalide « {bad} »")), "{e}");
            assert!(e.contains("attendu : text ou json"), "{e}");
        }
        assert!(err(r#"{"format":3}"#).contains("« format » doit être une chaîne"));
    }

    #[test]
    fn command_defaults_to_sort() {
        assert!(matches!(
            super::parse(r#"{"source":"s"}"#).unwrap(),
            ConfigFile::Sort(_)
        ));
        assert!(matches!(
            super::parse(r#"{"command":"sort","source":"s"}"#).unwrap(),
            ConfigFile::Sort(_)
        ));
    }

    #[test]
    fn undo_command() {
        let u = undo(r#"{"command":"undo"}"#);
        assert!(u.journal.is_none() && !u.dry_run && !u.quiet);
        assert_eq!(u.format, Format::Text);
        let u = undo(
            r#"{"command":"undo","journal":"j.jsonl","dry_run":true,"format":"json","quiet":true}"#,
        );
        assert_eq!(u.journal.as_deref(), Some("j.jsonl"));
        assert!(u.dry_run && u.quiet);
        assert_eq!(u.format, Format::Json);
    }

    #[test]
    fn undo_command_errors() {
        for key in [
            "source",
            "rules",
            "compress",
            "on_conflict",
            "verbose",
            "report",
        ] {
            let e = err(&format!(r#"{{"command":"undo","{key}":1}}"#));
            assert!(
                e.contains(&format!(
                    "« {key} » n'est pas utilisable avec command « undo »"
                )),
                "{e}"
            );
            assert!(e.contains("journal, dry_run, format, quiet"), "{e}");
        }
        assert!(err(r#"{"command":"undo","couleur":1}"#).starts_with("clé inconnue « couleur »"));
        assert!(err(r#"{"command":"undo","format":"yaml"}"#).contains("attendu : text ou json"));
        assert!(
            err(r#"{"command":"undo","quiet":"oui"}"#).contains("« quiet » doit être un booléen")
        );
        assert!(err(r#"{"command":"undo","journal":""}"#).contains("« journal » : "));
        assert!(err(r#"{"command":"undo","journal":"a\nb"}"#).contains("multilignes"));
    }

    #[test]
    fn clean_command() {
        let c = clean(r#"{"command":"clean"}"#);
        assert!(c.journal.is_none() && !c.dry_run && !c.quiet);
        assert_eq!(c.format, Format::Text);
        let c = clean(
            r#"{"command":"clean","journal":"j.jsonl","dry_run":true,"format":"json","quiet":true}"#,
        );
        assert_eq!(c.journal.as_deref(), Some("j.jsonl"));
        assert!(c.dry_run && c.quiet);
        assert_eq!(c.format, Format::Json);
    }

    #[test]
    fn clean_command_errors() {
        for key in [
            "source",
            "rules",
            "compress",
            "on_conflict",
            "verbose",
            "report",
        ] {
            let e = err(&format!(r#"{{"command":"clean","{key}":1}}"#));
            assert!(
                e.contains(&format!(
                    "« {key} » n'est pas utilisable avec command « clean »"
                )),
                "{e}"
            );
            assert!(e.contains("journal, dry_run, format, quiet"), "{e}");
        }
        assert!(err(r#"{"command":"clean","couleur":1}"#).starts_with("clé inconnue « couleur »"));
        assert!(err(r#"{"command":"clean","format":"yaml"}"#).contains("attendu : text ou json"));
        assert!(
            err(r#"{"command":"clean","quiet":"oui"}"#).contains("« quiet » doit être un booléen")
        );
        assert!(err(r#"{"command":"clean","journal":""}"#).contains("« journal » : "));
    }

    #[test]
    fn command_errors() {
        for bad in ["purge", "Clean", "Undo"] {
            let e = err(&format!(r#"{{"command":"{bad}"}}"#));
            assert!(
                e.contains(&format!("« command » invalide « {bad} »")),
                "{e}"
            );
            assert!(e.contains("attendu : sort, undo ou clean"), "{e}");
        }
        assert!(err(r#"{"command":3}"#).contains("« command » doit être une chaîne"));
    }

    #[test]
    fn errors() {
        assert!(err("{").starts_with("JSON invalide :"));
        assert_eq!(err("[]"), "l'objet JSON racine est attendu.");
        assert!(err(r#"{"couleur":"non"}"#).starts_with("clé inconnue « couleur »"));
        assert!(
            err(r#"{"rules":[{"pattern":"a","folder":"A","x":1}]}"#)
                .starts_with("clé inconnue « rules[1].x »")
        );
        assert!(err(r#"{"dry_run":"oui"}"#).contains("booléen"));
        assert!(err(r#"{"source":3}"#).contains("« source » doit être une chaîne"));
        assert!(err(r#"{"rules":{}}"#).contains("tableau"));
        assert!(err(r#"{"rules":[1]}"#).contains("« rules[1] » doit être un objet"));
        assert!(
            err(r#"{"rules":[{"folder":"A"}]}"#).contains("« rules[1].pattern » est obligatoire")
        );
        assert!(
            err(r#"{"rules":[{"pattern":"a","folder":"A","type":"x"}]}"#)
                .contains("« rules[1].type » invalide « x »")
        );
        assert!(err(r#"{"source":""}"#).contains("« source » : La chaîne ne doit pas être vide."));
        assert!(err(r#"{"source":"a\nb"}"#).contains("multilignes"));
    }

    #[test]
    fn missing_file() {
        assert!(
            load("/nonexistent/x.json")
                .unwrap_err()
                .starts_with("Fichier de configuration introuvable :")
        );
    }
}
