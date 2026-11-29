//! Verbosité, séparation stdout/stderr et `--format json`.

mod common;
use common::*;
use serde_json::Value;

fn json_lines(out: &std::process::Output) -> Vec<Value> {
    stdout(out)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("ligne non JSON {l:?} : {e}")))
        .collect()
}

#[test]
fn default_output_keeps_prefixes_and_bilan() {
    let sb = sandbox();
    sb.file("facture.txt", "x").file("autre.txt", "x");
    let out = sb.run(&["-r", "facture", "A"]);
    let so = stdout(&out);
    assert!(so.contains("[DEPLACE] "), "{so}");
    assert!(so.contains("[NON CLASSE] "), "{so}");
    assert!(so.contains("Bilan : 1 fichiers déplacés"), "{so}");
    assert!(!so.contains("[règle"), "{so}");
}

#[test]
fn quiet_prints_only_bilan_on_stdout() {
    let sb = sandbox();
    sb.file("facture.txt", "x").file("autre.txt", "x");
    let out = sb.run(&["-r", "facture", "A", "--quiet"]);
    let so = stdout(&out);
    assert!(so.contains("Bilan :"), "{so}");
    for tag in ["[DEPLACE]", "[NON CLASSE]", "[DRY-RUN]", "[CONVERTI]"] {
        assert!(!so.contains(tag), "{tag} dans {so}");
    }
}

#[test]
fn quiet_still_reports_conflicts_on_stderr_only() {
    let sb = sandbox();
    sb.file("a.txt", "s");
    common::write(&sb.dest.join("X/a.txt"), b"existant");
    let out = sb.run(&["-r", "a", "X", "--quiet"]);
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("[CONFLIT]"));
    assert!(!stdout(&out).contains("CONFLIT"), "{}", stdout(&out));
}

#[test]
fn verbose_adds_rule_and_vv_adds_scope() {
    let sb = sandbox();
    sb.file("facture.txt", "x").file("zzz.txt", "x");
    let v = stdout(&sb.run(&["-r", "facture", "A", "--otherwise", "B", "-v", "-n"]));
    assert!(
        v.lines()
            .any(|l| l.starts_with("[DRY-RUN] ") && l.ends_with("[règle : --rule 'facture']")),
        "{v}"
    );
    assert!(v.contains("[règle : --otherwise]"), "{v}");
    let vv = stdout(&sb.run(&["-r", "facture", "A", "-vv", "-n", "--name-only"]));
    assert!(vv.contains("[portée : nom]"), "{vv}");
    assert!(vv.contains("[aucune règle satisfaite]"), "{vv}");
}

#[test]
fn json_emits_one_valid_line_per_action() {
    let sb = sandbox();
    sb.file("facture.txt", "x").file("zzz.txt", "x");
    let out = sb.run(&["-r", "facture", "A", "--format", "json"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let lines = json_lines(&out);
    assert_eq!(lines.len(), 2, "{}", stdout(&out));
    let moved = lines.iter().find(|v| v["action"] == "deplace").unwrap();
    assert!(moved["source"].as_str().unwrap().ends_with("facture.txt"));
    assert!(moved["cible"].as_str().unwrap().ends_with("A/facture.txt"));
    assert_eq!(moved["regle"]["motif"], "facture");
    assert_eq!(moved["resultat"], "ok");
    let un = lines.iter().find(|v| v["action"] == "non_classe").unwrap();
    assert!(un["cible"].is_null() && un["regle"].is_null());
    assert!(sb.dest.join("A/facture.txt").exists());
}

#[test]
fn json_dry_run_and_conflict_keep_stdout_clean() {
    let sb = sandbox();
    sb.file("a.txt", "s").file("b.txt", "s");
    common::write(&sb.dest.join("X/a.txt"), b"existant");
    let out = sb.run(&["-r", "txt", "X", "--format", "json", "-n"]);
    assert_eq!(code(&out), 1);
    let lines = json_lines(&out);
    assert_eq!(lines.len(), 1, "{}", stdout(&out));
    assert_eq!(lines[0]["action"], "simule");
    assert_eq!(lines[0]["resultat"], "simule");
    assert!(stderr(&out).contains("[CONFLIT]"));
}

#[test]
fn json_with_dashboard_is_refused() {
    let sb = sandbox();
    sb.file("a.txt", "s");
    let out = sb.run(&["-r", "a", "X", "--format", "json", "-p"]);
    assert_eq!(code(&out), 2);
    assert!(stdout(&out).is_empty());
}

#[test]
fn dashboard_details_go_to_stderr() {
    let sb = sandbox();
    sb.file("a.txt", "s");
    common::write(&sb.dest.join("X/a.txt"), b"existant");
    let out = sb.run(&["-r", "a", "X", "-p"]);
    assert_eq!(code(&out), 1);
    assert!(!stdout(&out).contains("DETAILS DES"), "{}", stdout(&out));
    assert!(stderr(&out).contains("DETAILS DES CONFLITS"));
}

#[test]
fn hide_unmatched_short_flag_is_unchanged() {
    let sb = sandbox();
    sb.file("zzz.txt", "x").file("facture.txt", "x");
    let out = sb.run(&["-r", "facture", "A", "-q"]);
    assert!(!stdout(&out).contains("NON CLASSE"));
    assert!(stdout(&out).contains("[DEPLACE]"));
}
