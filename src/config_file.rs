//! Lecture d'un fichier de configuration JSON (`--config`) vers des `RawOptions`.

use crate::cli::{Kind, RawOptions, Rule, text};
use serde_json::{Map, Value};

const KEYS: [&str; 5] = ["source", "destination", "rules", "otherwise", "dry_run"];
const RULE_KEYS: [&str; 3] = ["pattern", "folder", "type"];

pub fn load(path: &str) -> Result<RawOptions, String> {
    let content = std::fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("Fichier de configuration introuvable : {path}")
        } else {
            format!("Fichier de configuration illisible « {path} » : {e}")
        }
    })?;
    parse(&content).map_err(|e| format!("Configuration « {path} » : {e}"))
}

fn parse(content: &str) -> Result<RawOptions, String> {
    let value: Value = serde_json::from_str(content).map_err(|e| format!("JSON invalide : {e}"))?;
    let Value::Object(obj) = value else {
        return Err("l'objet JSON racine est attendu.".into());
    };
    check_keys(&obj, &KEYS, "")?;
    let mut raw = RawOptions {
        source: opt_text(&obj, "source")?,
        destination: opt_text(&obj, "destination")?,
        otherwise: opt_text(&obj, "otherwise")?,
        ..RawOptions::default()
    };
    if let Some(v) = obj.get("dry_run") {
        raw.dry_run = v
            .as_bool()
            .ok_or("« dry_run » doit être un booléen (true ou false).")?;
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

    fn err(json: &str) -> String {
        parse(json).unwrap_err()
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
    fn errors() {
        assert!(err("{").starts_with("JSON invalide :"));
        assert_eq!(err("[]"), "l'objet JSON racine est attendu.");
        assert!(err(r#"{"flat":true}"#).starts_with("clé inconnue « flat »"));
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
