//! `--config` : tri piloté par un fichier JSON, de bout en bout.

mod common;
use common::*;

fn json_for(sb: &Sandbox, extra: &str) -> String {
    format!(
        r#"{{"source":{:?},"destination":{:?},{extra}}}"#,
        sb.src.to_str().unwrap(),
        sb.dest.to_str().unwrap()
    )
}

fn run_config(sb: &Sandbox, json: &str, extra_args: &[&str]) -> std::process::Output {
    let f = sb.tmp.path().join("conf.json");
    write(&f, json.as_bytes());
    run_in(
        sb.tmp.path(),
        &[&["--config", f.to_str().unwrap()], extra_args].concat(),
    )
}

#[test]
fn config_sorts_like_equivalent_command_line() {
    let a = sandbox();
    a.file("facture_1.txt", "x")
        .file("photo.txt", "x")
        .file("autre.bin", "x");
    let json = json_for(
        &a,
        r#""rules":[{"pattern":"facture","folder":"A"},{"pattern":"photo","folder":"B"}],"otherwise":"Reste""#,
    );
    let out = run_config(&a, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));

    let b = sandbox();
    b.file("facture_1.txt", "x")
        .file("photo.txt", "x")
        .file("autre.bin", "x");
    let out = b.run(&[
        "-r",
        "facture",
        "A",
        "-r",
        "photo",
        "B",
        "--otherwise",
        "Reste",
    ]);
    assert_eq!(code(&out), 0);
    assert_eq!(a.dest_tree(), b.dest_tree());
    assert_eq!(a.src_tree(), b.src_tree());
    assert!(a.dest_tree().contains("A/facture_1.txt"));
}

#[test]
fn config_keeps_rule_order_with_exclusion() {
    let sb = sandbox();
    sb.file("tmp_a.txt", "x").file("keep.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"tmp_","folder":"Tmp","type":"rule-not"},{"pattern":".","folder":"Tout"}]"#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    // La règle d'exclusion passe en premier : keep.txt -> Tmp, tmp_a.txt -> Tout.
    assert_eq!(
        sb.dest_tree(),
        set(&["Tmp/", "Tmp/keep.txt", "Tout/", "Tout/tmp_a.txt"])
    );
}

#[test]
fn config_dry_run_moves_nothing() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"A"}],"dry_run":true"#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0);
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
    assert!(sb.dest_tree().is_empty());
}

#[test]
fn config_relative_paths_use_current_dir() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let json = r#"{"source":"src","destination":"dest","rules":[{"pattern":"a","folder":"A"}]}"#;
    let out = run_config(&sb, json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["A/", "A/a.txt"]));
}

#[test]
fn config_errors_are_clear() {
    let sb = sandbox();
    for (json, needle) in [
        ("{", "JSON invalide"),
        (r#"{"source":"s","flat":true}"#, "clé inconnue « flat »"),
        (r#"{"source":"s","dry_run":"oui"}"#, "booléen"),
        (
            r#"{"source":"s"}"#,
            "Indiquer au moins une règle ou --otherwise.",
        ),
        (
            r#"{"source":"s","rules":[{"pattern":"(","folder":"A"}]}"#,
            "Expression régulière invalide",
        ),
    ] {
        let out = run_config(&sb, json, &[]);
        assert_ne!(code(&out), 0, "{json}");
        assert!(stderr(&out).contains(needle), "{json} -> {}", stderr(&out));
    }
    let out = run_in(sb.tmp.path(), &["--config", "absent.json"]);
    assert_ne!(code(&out), 0);
    assert!(stderr(&out).contains("Fichier de configuration introuvable"));
}

#[test]
fn config_is_exclusive() {
    let sb = sandbox();
    let json = json_for(&sb, r#""otherwise":"Z""#);
    for extra in [
        &["--flat"][..],
        &["-n"],
        &["--format", "json"],
        &["SRC", "DEST"],
        &["--completions", "bash"],
    ] {
        let out = run_config(&sb, &json, extra);
        assert_ne!(code(&out), 0, "{extra:?}");
        assert!(
            stderr(&out).contains("--config est exclusif"),
            "{extra:?} -> {}",
            stderr(&out)
        );
    }
}
