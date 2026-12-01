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
        (
            r#"{"source":"s","couleur":"non"}"#,
            "clé inconnue « couleur »",
        ),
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

/// Bac à sable avec une règle et un conflit prêt : `a.txt` (source) face à `T/a.txt` (cible).
fn override_sandbox(extra_json: &str) -> (Sandbox, String) {
    let sb = sandbox();
    sb.file("a.txt", "new");
    write(&sb.dest.join("T/a.txt"), b"old");
    let json = json_for(
        &sb,
        &format!(r#""rules":[{{"pattern":"a","folder":"T"}}]{extra_json}"#),
    );
    (sb, json)
}

#[test]
fn config_cli_dry_run_overrides_file() {
    let sb = sandbox();
    sb.file("a.txt", "new");
    let json = json_for(&sb, r#""rules":[{"pattern":"a","folder":"T"}]"#);
    let out = run_config(&sb, &json, &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("[DRY-RUN]"), "{}", stdout(&out));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_cli_format_and_dashboard_override_file() {
    let (sb, json) = override_sandbox("");
    let out = run_config(&sb, &json, &["--format", "json", "-n"]);
    for l in stdout(&out).lines() {
        serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("{l:?} : {e}"));
    }
    let out = run_config(&sb, &json, &["-p"]);
    assert_eq!(code(&out), 1);
    assert!(
        stderr(&out).contains("DETAILS DES CONFLITS"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn config_cli_on_conflict_and_destination_override_file() {
    let (sb, json) = override_sandbox(r#","on_conflict":"skip""#);
    let out = run_config(&sb, &json, &["--on-conflict", "rename"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(
        std::fs::read_to_string(sb.dest.join("T/a-1.txt")).unwrap(),
        "new"
    );

    let (sb, json) = override_sandbox("");
    let other = sb.tmp.path().join("autre");
    std::fs::create_dir_all(&other).unwrap();
    let out = run_config(&sb, &json, &["-d", other.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(other.join("T/a.txt").exists());
}

#[test]
fn config_keeps_file_values_for_options_not_on_command_line() {
    let sb = sandbox();
    sb.file("FACTURE.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"facture","folder":"A"}],"ignore_case":true"#,
    );
    let out = run_config(&sb, &json, &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(!stdout(&out).contains("NON CLASSE"), "{}", stdout(&out));
}

#[test]
fn config_validations_apply_to_the_merged_options() {
    for (extra_json, args, needle) in [
        (
            r#","name_only":true"#,
            &["--content-only"][..],
            "--name-only et --content-only sont incompatibles",
        ),
        (
            r#","quiet":true"#,
            &["-v"][..],
            "--verbose et --quiet sont incompatibles",
        ),
        (
            "",
            &["--keep-originals"][..],
            "--keep-originals nécessite --compress",
        ),
        (
            r#","dashboard":true"#,
            &["--format", "json"][..],
            "--format json est incompatible avec --dashboard",
        ),
    ] {
        let (sb, json) = override_sandbox(extra_json);
        let out = run_config(&sb, &json, args);
        assert_eq!(code(&out), 2, "{args:?}: {}", stderr(&out));
        assert!(stderr(&out).contains(needle), "{args:?}: {}", stderr(&out));
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
    }
    // `compress` vient du fichier, `--keep-originals` de la ligne de commande (simulation : sans outils).
    let (sb, json) = override_sandbox(r#","compress":true"#);
    let out = run_config(&sb, &json, &["--keep-originals", "-n"]);
    assert_eq!(code(&out), 1, "{}{}", stdout(&out), stderr(&out));
    assert!(
        !stderr(&out).contains("nécessite --compress"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn config_refuses_options_that_cannot_be_combined() {
    let (sb, json) = override_sandbox("");
    for (args, name) in [
        (&["SRC", "DEST"][..], "SOURCE DESTINATION"),
        (&["--completions", "bash"][..], "--completions"),
    ] {
        let out = run_config(&sb, &json, args);
        assert_eq!(code(&out), 2, "{args:?}: {}", stderr(&out));
        assert!(
            stderr(&out).contains(&format!(
                "« {name} » ne peut pas être combinée avec --config"
            )),
            "{args:?}: {}",
            stderr(&out)
        );
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
    }
    // Fichier undo : une option de tri reste refusée.
    let out = run_config(&sb, r#"{"command":"undo"}"#, &["--rule", "x", "Y"]);
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("n'est pas utilisable avec command « undo »"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn config_cli_rules_come_before_file_rules() {
    let sb = sandbox();
    sb.file("urgent_a.txt", "x").file("autre_a.txt", "x");
    let json = json_for(&sb, r#""rules":[{"pattern":"a","folder":"J"}]"#);
    // Sans règle CLI : le fichier seul se comporte comme avant.
    let out = run_config(&sb, &json, &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let out = run_config(&sb, &json, &["--rule", "urgent", "P"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&["P/", "P/urgent_a.txt", "J/", "J/autre_a.txt"])
    );
}

#[test]
fn config_cli_rule_order_is_kept_and_wins_over_file() {
    let json_rules = r#""rules":[{"pattern":"a","folder":"J"}]"#;
    // --rule-not puis --rule : la règle négative est première.
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = run_config(
        &sb,
        &json_for(&sb, json_rules),
        &["--rule-not", "zzz", "N", "--rule", "a", "P"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["N/", "N/a.txt"]));
    // Ordre inverse : --rule d'abord, avant celle du fichier aussi.
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = run_config(
        &sb,
        &json_for(&sb, json_rules),
        &["--rule", "a", "P", "--rule-not", "zzz", "N"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["P/", "P/a.txt"]));
}

#[test]
fn config_cli_rule_alone_is_enough() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = run_config(&sb, &json_for(&sb, r#""dry_run":false"#), &[]);
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("Indiquer au moins une règle ou --otherwise."),
        "{}",
        stderr(&out)
    );
    let out = run_config(
        &sb,
        &json_for(&sb, r#""dry_run":false"#),
        &["--rule", "a", "T"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["T/", "T/a.txt"]));
}

#[test]
fn config_cli_excludes_add_to_file_excludes() {
    let sb = sandbox();
    sb.file("x.tmp", "x")
        .file("cache/y.txt", "x")
        .file("z.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"\\.","folder":"T"}],"exclude":["\\.tmp$"]"#,
    );
    let out = run_config(&sb, &json, &["--exclude", "^cache/"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(sb.src_tree().contains("x.tmp"), "{:?}", sb.src_tree());
    assert!(sb.src_tree().contains("cache/y.txt"), "{:?}", sb.src_tree());
    assert_eq!(sb.dest_tree(), set(&["T/", "T/z.txt"]));
}

#[test]
fn config_cli_invalid_regexes_are_refused() {
    for (args, needle) in [
        (&["--rule", "(", "X"][..], "Expression régulière invalide"),
        (
            &["--exclude", "("][..],
            "Expression régulière d'exclusion invalide",
        ),
    ] {
        let (sb, json) = override_sandbox("");
        let out = run_config(&sb, &json, args);
        assert_eq!(code(&out), 2, "{args:?}: {}", stderr(&out));
        assert!(stderr(&out).contains(needle), "{args:?}: {}", stderr(&out));
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
    }
}

#[test]
fn config_ignore_case() {
    let sb = sandbox();
    sb.file("FACTURE.txt", "x");
    let rules = r#""rules":[{"pattern":"facture","folder":"A"}]"#;
    let out = run_config(&sb, &json_for(&sb, rules), &[]);
    assert_eq!(code(&out), 0);
    assert!(sb.dest_tree().is_empty());
    assert_eq!(sb.src_tree(), set(&["FACTURE.txt"]));

    let out = run_config(
        &sb,
        &json_for(&sb, &format!(r#"{rules},"ignore_case":true"#)),
        &[],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["A/", "A/FACTURE.txt"]));
}

#[test]
fn config_name_only_and_content_only() {
    let rules = r#""rules":[{"pattern":"secret","folder":"A"}]"#;
    // name_only : seul le contenu correspond -> non classé.
    let sb = sandbox();
    sb.file("note.txt", "secret");
    let out = run_config(
        &sb,
        &json_for(&sb, &format!(r#"{rules},"name_only":true"#)),
        &[],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(sb.dest_tree().is_empty());
    // sans la clé : classé par le contenu.
    let out = run_config(&sb, &json_for(&sb, rules), &[]);
    assert_eq!(code(&out), 0);
    assert_eq!(sb.dest_tree(), set(&["A/", "A/note.txt"]));

    // content_only : seul le nom correspond -> non classé.
    let sb = sandbox();
    sb.file("secret.txt", "rien");
    let out = run_config(
        &sb,
        &json_for(&sb, &format!(r#"{rules},"content_only":true"#)),
        &[],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(sb.dest_tree().is_empty());
    assert_eq!(sb.src_tree(), set(&["secret.txt"]));
}

#[test]
fn config_name_only_and_content_only_are_refused() {
    let sb = sandbox();
    sb.file("secret.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"secret","folder":"A"}],"name_only":true,"content_only":true"#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_ne!(code(&out), 0);
    assert!(stderr(&out).contains("--name-only et --content-only sont incompatibles"));
    assert_eq!(sb.src_tree(), set(&["secret.txt"]));
    assert!(sb.dest_tree().is_empty());
}

#[test]
fn config_flat_like_command_line() {
    let a = sandbox();
    a.file("sub/facture.txt", "x");
    let json = json_for(
        &a,
        r#""rules":[{"pattern":"facture","folder":"A"}],"flat":true"#,
    );
    let out = run_config(&a, &json, &[]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));

    let b = sandbox();
    b.file("sub/facture.txt", "x");
    let out = b.run(&["-r", "facture", "A", "--flat"]);
    assert_eq!(code(&out), 0);
    assert_eq!(a.dest_tree(), b.dest_tree());
    assert_eq!(a.src_tree(), b.src_tree());

    // Sans flat : sous-dossier conservé.
    let c = sandbox();
    c.file("sub/facture.txt", "x");
    let json = json_for(&c, r#""rules":[{"pattern":"facture","folder":"A"}]"#);
    run_config(&c, &json, &[]);
    assert_ne!(a.dest_tree(), c.dest_tree());
}

#[test]
fn config_exclude() {
    let sb = sandbox();
    sb.file("a.tmp", "x")
        .file("a.txt", "x")
        .file("skip/b.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a|b","folder":"A"}],"exclude":["\\.tmp$","^skip/"]"#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["A/", "A/a.txt"]));
    assert!(sb.src_tree().contains("a.tmp"));
    assert!(sb.src_tree().contains("skip/b.txt"));
}

#[test]
fn config_exclude_invalid_regex_matches_command_line() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let json = json_for(&sb, r#""otherwise":"Z","exclude":["("]"#);
    let out = run_config(&sb, &json, &[]);
    assert_ne!(code(&out), 0);
    assert!(stderr(&out).contains("Expression régulière d'exclusion invalide"));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_keep_originals_requires_compress() {
    // Toujours exécuté : rejeté avant tout accès aux outils.
    let sb = sandbox();
    sb.file("a.txt", "x");
    let json = json_for(&sb, r#""otherwise":"Reste","keep_originals":true"#);
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("--keep-originals nécessite --compress"));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
    assert!(sb.dest_tree().is_empty());
}

#[test]
fn config_compress_is_forwarded() {
    // PATH vidé : l'erreur « nécessite cwebp » prouve que la clé est prise en compte.
    let sb = sandbox();
    sb.file("a.png", "x");
    let json = json_for(&sb, r#""otherwise":"Reste","compress":true"#);
    let f = sb.tmp.path().join("conf.json");
    write(&f, json.as_bytes());
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_sort-files"))
        .args(["--config", f.to_str().unwrap()])
        .env("PATH", "")
        .current_dir(sb.tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("--compress nécessite"));
    assert_eq!(sb.src_tree(), set(&["a.png"]));
}

#[test]
fn config_compress_and_keep_originals_like_command_line() {
    if !tool_available("cwebp", "-version") || !tool_available("ffmpeg", "-version") {
        eprintln!("SKIP : cwebp/ffmpeg absents");
        return;
    }
    let make = |sb: &Sandbox| {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "quiet", "-f", "lavfi", "-i", "color=c=red:s=256x256"])
            .args(["-frames:v", "1"])
            .arg(sb.src.join("p.png"))
            .status()
            .unwrap()
            .success();
        assert!(ok, "génération du PNG de test");
    };
    let a = sandbox();
    make(&a);
    let json = json_for(
        &a,
        r#""rules":[{"pattern":"p","folder":"I"}],"compress":true,"keep_originals":true"#,
    );
    let out = run_config(&a, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));

    let b = sandbox();
    make(&b);
    let out = b.run(&["-c", "--keep-originals", "-r", "p", "I"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));

    assert_eq!(a.src_tree(), b.src_tree());
    assert_eq!(a.dest_tree(), b.dest_tree());
    assert!(a.src_tree().contains("p.png"));
}

/// Cible existante `T/a.txt`="old" (reculée d'1 h), source `a.txt`="new".
fn conflict_setup(sb: &Sandbox) {
    sb.file("a.txt", "new");
    let t = sb.dest.join("T/a.txt");
    write(&t, b"old");
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&t)
        .unwrap()
        .set_modified(past)
        .unwrap();
}

fn read_dest(sb: &Sandbox, rel: &str) -> String {
    std::fs::read_to_string(sb.dest.join(rel)).unwrap()
}

#[test]
fn config_on_conflict_skip_is_default() {
    for extra in ["", r#","on_conflict":"skip""#] {
        let sb = sandbox();
        conflict_setup(&sb);
        let json = json_for(
            &sb,
            &format!(r#""rules":[{{"pattern":"a","folder":"T"}}]{extra}"#),
        );
        let out = run_config(&sb, &json, &[]);
        assert_eq!(code(&out), 1, "{}{}", stdout(&out), stderr(&out));
        assert!(stdout(&out).contains("1 conflits"), "{}", stdout(&out));
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
        assert_eq!(read_dest(&sb, "T/a.txt"), "old");
    }
}

#[test]
fn config_on_conflict_rename() {
    let sb = sandbox();
    conflict_setup(&sb);
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"T"}],"on_conflict":"rename""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&[]));
    assert_eq!(read_dest(&sb, "T/a.txt"), "old");
    assert_eq!(read_dest(&sb, "T/a-1.txt"), "new");
}

#[test]
fn config_on_conflict_overwrite_older() {
    let sb = sandbox();
    conflict_setup(&sb);
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"T"}],"on_conflict":"overwrite-older""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&[]));
    assert_eq!(read_dest(&sb, "T/a.txt"), "new");
}

#[test]
fn config_on_conflict_unknown_value_is_refused() {
    let sb = sandbox();
    conflict_setup(&sb);
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"T"}],"on_conflict":"overwrite""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("skip, rename ou overwrite-older"),
        "{}",
        stderr(&out)
    );
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
    assert_eq!(read_dest(&sb, "T/a.txt"), "old");
}

#[test]
fn config_report_like_command_line() {
    let a = sandbox();
    a.file("facture.txt", "x").file("autre.bin", "x");
    let json = json_for(
        &a,
        r#""rules":[{"pattern":"facture","folder":"A"}],"otherwise":"Reste","report":"rapport.json""#,
    );
    let out = run_config(&a, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    // Chemin relatif : créé dans le dossier courant (sb.tmp).
    let rep: serde_json::Value =
        serde_json::from_slice(&std::fs::read(a.tmp.path().join("rapport.json")).unwrap()).unwrap();

    let b = sandbox();
    b.file("facture.txt", "x").file("autre.bin", "x");
    let path = b.tmp.path().join("cli.json");
    let out = b.run(&[
        "-r",
        "facture",
        "A",
        "--otherwise",
        "Reste",
        "--report",
        path.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let cli: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(rep["totaux"], cli["totaux"]);
    assert_eq!(a.dest_tree(), b.dest_tree());
}

#[test]
fn config_journal_is_written_where_asked_and_undoable() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"T"}],"journal":"run.jsonl""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let j = sb.tmp.path().join("run.jsonl");
    assert!(j.is_file());
    assert_eq!(sb.src_tree(), set(&[]));
    let out = run_in(sb.tmp.path(), &["undo", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_journal_is_not_written_in_dry_run() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"T"}],"dry_run":true,"journal":"run.jsonl""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(!sb.tmp.path().join("run.jsonl").exists());
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_report_and_journal_paths_are_refused_like_command_line() {
    for (key, extra, needle) in [
        ("report", "existing", "Le fichier de rapport existe déjà"),
        ("report", "no_dir/r.json", "Dossier du rapport inexistant"),
        ("journal", "existing", "existe déjà"),
        ("journal", "no_dir/j.jsonl", "Dossier du journal inexistant"),
    ] {
        let sb = sandbox();
        sb.file("a.txt", "x");
        write(&sb.tmp.path().join("existing"), b"x");
        let json = json_for(
            &sb,
            &format!(r#""rules":[{{"pattern":"a","folder":"T"}}],"{key}":"{extra}""#),
        );
        let out = run_config(&sb, &json, &[]);
        assert_eq!(code(&out), 2, "{key} {extra}: {}", stderr(&out));
        assert!(
            stderr(&out).contains(needle),
            "{key} {extra}: {}",
            stderr(&out)
        );
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
    }
    // Dans SOURCE : refusé.
    let sb = sandbox();
    sb.file("a.txt", "x");
    let inside = sb.src.join("j.jsonl");
    let json = json_for(
        &sb,
        &format!(
            r#""rules":[{{"pattern":"a","folder":"T"}}],"journal":{:?}"#,
            inside.to_str().unwrap()
        ),
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(stderr(&out).contains("ne doit pas être dans SOURCE"));
}

fn display_run(extra: &str) -> (Sandbox, std::process::Output) {
    let sb = sandbox();
    sb.file("facture.txt", "x").file("zzz.txt", "x");
    let json = json_for(
        &sb,
        &format!(r#""rules":[{{"pattern":"facture","folder":"A"}}],"otherwise":"B"{extra}"#),
    );
    let out = run_config(&sb, &json, &[]);
    (sb, out)
}

#[test]
fn config_format_json_emits_json_lines() {
    let (_sb, out) = display_run(r#","format":"json""#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let lines: Vec<_> = stdout(&out).lines().map(str::to_owned).collect();
    assert!(lines.len() >= 2);
    for l in &lines {
        serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("{l:?} : {e}"));
    }
}

#[test]
fn config_quiet_prints_only_bilan() {
    let (_sb, out) = display_run(r#","quiet":true"#);
    let so = stdout(&out);
    assert!(so.contains("Bilan :"), "{so}");
    assert!(
        !so.contains("[DEPLACE]") && !so.contains("[NON CLASSE]"),
        "{so}"
    );
}

#[test]
fn config_verbose_levels() {
    let (_sb, out) = display_run(r#","dry_run":true,"verbose":1"#);
    let so = stdout(&out);
    assert!(so.contains("[règle : --rule 'facture']"), "{so}");
    assert!(!so.contains("[portée"), "{so}");
    let (_sb, out) = display_run(r#","dry_run":true,"verbose":2,"name_only":true"#);
    assert!(stdout(&out).contains("[portée : nom]"), "{}", stdout(&out));
}

#[test]
fn config_hide_unmatched() {
    let sb = sandbox();
    sb.file("zzz.txt", "x").file("facture.txt", "x");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"facture","folder":"A"}],"hide_unmatched":true"#,
    );
    let out = run_config(&sb, &json, &[]);
    assert!(!stdout(&out).contains("NON CLASSE"), "{}", stdout(&out));
    assert!(stdout(&out).contains("[DEPLACE]"));
}

#[test]
fn config_dashboard_details_go_to_stderr() {
    let sb = sandbox();
    sb.file("a.txt", "s");
    write(&sb.dest.join("X/a.txt"), b"existant");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"a","folder":"X"}],"dashboard":true"#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 1);
    assert!(!stdout(&out).contains("DETAILS DES"), "{}", stdout(&out));
    assert!(stderr(&out).contains("DETAILS DES CONFLITS"));
}

#[test]
fn config_forbidden_display_combinations_are_refused() {
    for (extra, needle) in [
        (
            r#","verbose":1,"quiet":true"#,
            "--verbose et --quiet sont incompatibles",
        ),
        (
            r#","format":"json","dashboard":true"#,
            "--format json est incompatible avec --dashboard",
        ),
        (r#","format":"yaml""#, "attendu : text ou json"),
    ] {
        let (sb, out) = display_run(extra);
        assert_eq!(code(&out), 2, "{extra}: {}", stderr(&out));
        assert!(stderr(&out).contains(needle), "{extra}: {}", stderr(&out));
        assert_eq!(sb.src_tree(), set(&["facture.txt", "zzz.txt"]));
        assert!(sb.dest_tree().is_empty());
    }
}

fn run_undo_config(sb: &Sandbox, extra: &str) -> std::process::Output {
    let f = sb.tmp.path().join("undo.json");
    write(&f, format!(r#"{{"command":"undo"{extra}}}"#).as_bytes());
    run_in(sb.tmp.path(), &["--config", f.to_str().unwrap()])
}

#[test]
fn config_undo_roundtrip_with_explicit_journal() {
    let sb = sandbox();
    sb.file("a.txt", "alpha").file("sub/b.txt", "beta");
    let before = sb.src_tree();
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"txt","folder":"T"}],"journal":"run.jsonl""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&[]));

    let out = run_undo_config(&sb, r#","journal":"run.jsonl""#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), before);
}

#[test]
fn config_undo_without_journal_uses_latest() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(&sb, r#""rules":[{"pattern":"txt","folder":"T"}]"#);
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&[]));

    let out = run_undo_config(&sb, "");
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_undo_dry_run_restores_nothing() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"txt","folder":"T"}],"journal":"run.jsonl""#,
    );
    assert_eq!(code(&run_config(&sb, &json, &[])), 0);
    let out = run_undo_config(&sb, r#","journal":"run.jsonl","dry_run":true"#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(
        stdout(&out).contains("restaurations prévues"),
        "{}",
        stdout(&out)
    );
    assert_eq!(sb.src_tree(), set(&[]));
}

#[test]
fn config_undo_format_json_and_quiet() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"txt","folder":"T"}],"journal":"run.jsonl""#,
    );
    assert_eq!(code(&run_config(&sb, &json, &[])), 0);
    let out = run_undo_config(
        &sb,
        r#","journal":"run.jsonl","dry_run":true,"format":"json""#,
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    for l in stdout(&out).lines() {
        serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("{l:?} : {e}"));
    }
    let out = run_undo_config(&sb, r#","journal":"run.jsonl","dry_run":true,"quiet":true"#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(!stdout(&out).contains("Journal :"), "{}", stdout(&out));
}

#[test]
fn config_undo_refuses_sort_keys_and_unknown_command() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    for (extra, needle) in [
        (
            r#","source":"s""#,
            "« source » n'est pas utilisable avec command « undo »",
        ),
        (
            r#","compress":true"#,
            "n'est pas utilisable avec command « undo »",
        ),
    ] {
        let out = run_undo_config(&sb, extra);
        assert_eq!(code(&out), 2, "{extra}: {}", stderr(&out));
        assert!(stderr(&out).contains(needle), "{extra}: {}", stderr(&out));
    }
    let f = sb.tmp.path().join("bad.json");
    write(&f, br#"{"command":"purge"}"#);
    let out = run_in(sb.tmp.path(), &["--config", f.to_str().unwrap()]);
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("attendu : sort, undo ou clean"),
        "{}",
        stderr(&out)
    );
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_undo_missing_journal_exits_2_like_command_line() {
    let sb = sandbox();
    let out = run_undo_config(&sb, r#","journal":"absent.jsonl""#);
    let cli = run_in(sb.tmp.path(), &["undo", "absent.jsonl"]);
    assert_eq!(code(&out), 2);
    assert_eq!(code(&out), code(&cli));
    assert_eq!(stderr(&out), stderr(&cli));
}

fn run_clean_config(sb: &Sandbox, extra: &str) -> std::process::Output {
    let f = sb.tmp.path().join("clean.json");
    write(&f, format!(r#"{{"command":"clean"{extra}}}"#).as_bytes());
    run_in(sb.tmp.path(), &["--config", f.to_str().unwrap()])
}

#[test]
fn config_clean_ignores_plain_moves() {
    // Sans outils : un simple déplacement n'est jamais supprimé par clean.
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"txt","folder":"T"}],"journal":"run.jsonl""#,
    );
    assert_eq!(code(&run_config(&sb, &json, &[])), 0);
    let out = run_clean_config(&sb, r#","journal":"run.jsonl""#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["T/", "T/a.txt"]));
    assert_eq!(sb.src_tree(), set(&[]));
}

#[test]
fn config_clean_without_journal_uses_latest_and_supports_dry_run_json_quiet() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(&sb, r#""rules":[{"pattern":"txt","folder":"T"}]"#);
    assert_eq!(code(&run_config(&sb, &json, &[])), 0);
    for extra in [r#","dry_run":true"#, r#","quiet":true"#] {
        let out = run_clean_config(&sb, extra);
        assert_eq!(code(&out), 0, "{extra}: {}{}", stdout(&out), stderr(&out));
    }
    let out = run_clean_config(&sb, r#","format":"json""#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    for l in stdout(&out).lines() {
        serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("{l:?} : {e}"));
    }
}

#[test]
fn config_clean_after_keep_originals_deletes_originals() {
    if !tool_available("cwebp", "-version") || !tool_available("ffmpeg", "-version") {
        eprintln!("SKIP : cwebp/ffmpeg absents");
        return;
    }
    let sb = sandbox();
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "quiet", "-f", "lavfi", "-i", "color=c=red:s=256x256"])
        .args(["-frames:v", "1"])
        .arg(sb.src.join("p.png"))
        .status()
        .unwrap()
        .success();
    assert!(ok, "génération du PNG de test");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"p","folder":"I"}],"compress":true,"keep_originals":true,"journal":"run.jsonl""#,
    );
    let out = run_config(&sb, &json, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(sb.src.join("p.png").exists());

    let out = run_clean_config(&sb, r#","journal":"run.jsonl""#);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(
        stdout(&out).contains("1 originaux supprimés"),
        "{}",
        stdout(&out)
    );
    assert_eq!(sb.src_tree(), set(&[]));
    assert!(sb.dest.join("I/p.webp").exists());
}

#[test]
fn config_clean_refuses_sort_keys() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    for extra in [r#","source":"s""#, r#","compress":true"#] {
        let out = run_clean_config(&sb, extra);
        assert_eq!(code(&out), 2, "{extra}: {}", stderr(&out));
        assert!(
            stderr(&out).contains("n'est pas utilisable avec command « clean »"),
            "{extra}: {}",
            stderr(&out)
        );
    }
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_clean_missing_journal_exits_2_like_command_line() {
    let sb = sandbox();
    let out = run_clean_config(&sb, r#","journal":"absent.jsonl""#);
    let cli = run_in(sb.tmp.path(), &["clean", "absent.jsonl"]);
    assert_eq!(code(&out), 2);
    assert_eq!(code(&out), code(&cli));
    assert_eq!(stderr(&out), stderr(&cli));
}

#[test]
fn help_mentions_config_file_mode() {
    let sb = sandbox();
    let out = run_in(sb.tmp.path(), &["--help"]);
    assert_eq!(code(&out), 0);
    let h = stdout(&out);
    for needle in ["--config", "command", "undo", "clean", "surchargent"] {
        assert!(h.contains(needle), "{needle} absent de l'aide");
    }
    for banned in ["exclusif", "exclusivité"] {
        assert!(!h.to_lowercase().contains(banned), "{banned} dans l'aide");
    }
}

fn run_cmd_config(sb: &Sandbox, command: &str, extra: &str, args: &[&str]) -> std::process::Output {
    let f = sb.tmp.path().join("cmd.json");
    write(
        &f,
        format!(r#"{{"command":"{command}"{extra}}}"#).as_bytes(),
    );
    run_in(
        sb.tmp.path(),
        &[&["--config", f.to_str().unwrap()], args].concat(),
    )
}

fn sorted_with_journal() -> Sandbox {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(
        &sb,
        r#""rules":[{"pattern":"txt","folder":"T"}],"journal":"run.jsonl""#,
    );
    assert_eq!(code(&run_config(&sb, &json, &[])), 0);
    sb
}

#[test]
fn config_undo_cli_dry_run_overrides_file() {
    let sb = sorted_with_journal();
    let out = run_cmd_config(&sb, "undo", r#","journal":"run.jsonl""#, &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(
        stdout(&out).contains("restaurations prévues"),
        "{}",
        stdout(&out)
    );
    assert_eq!(sb.src_tree(), set(&[]));
    // Sans option CLI : restauration réelle.
    let out = run_cmd_config(&sb, "undo", r#","journal":"run.jsonl""#, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn config_undo_cli_format_quiet_and_journal_override_file() {
    let sb = sorted_with_journal();
    let out = run_cmd_config(
        &sb,
        "undo",
        r#","journal":"absent.jsonl","dry_run":true"#,
        &["--journal", "run.jsonl", "--format", "json"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    for l in stdout(&out).lines() {
        serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("{l:?} : {e}"));
    }
    let out = run_cmd_config(
        &sb,
        "undo",
        r#","dry_run":true"#,
        &["--quiet", "--journal", "run.jsonl"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(!stdout(&out).contains("Journal :"), "{}", stdout(&out));
}

#[test]
fn config_undo_cli_without_journal_anywhere_uses_latest() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let json = json_for(&sb, r#""rules":[{"pattern":"txt","folder":"T"}]"#);
    assert_eq!(code(&run_config(&sb, &json, &[])), 0);
    let out = run_cmd_config(&sb, "undo", "", &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&[]));
    let out = run_cmd_config(&sb, "clean", "", &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
}

#[test]
fn config_clean_cli_overrides_file() {
    let sb = sorted_with_journal();
    // Le journal du fichier est introuvable : même échec qu'en CLI seule.
    let out = run_cmd_config(&sb, "clean", r#","journal":"absent.jsonl""#, &["-n"]);
    assert_eq!(code(&out), 2, "{}{}", stdout(&out), stderr(&out));
    // `--journal` en CLI l'emporte, `--format json` aussi.
    let out = run_cmd_config(
        &sb,
        "clean",
        r#","journal":"absent.jsonl""#,
        &["--journal", "run.jsonl", "--format", "json"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    for l in stdout(&out).lines() {
        serde_json::from_str::<serde_json::Value>(l).unwrap_or_else(|e| panic!("{l:?} : {e}"));
    }
    let out = run_cmd_config(
        &sb,
        "clean",
        r#","journal":"run.jsonl""#,
        &["-n", "--quiet"],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["T/", "T/a.txt"]));
}

#[test]
fn config_undo_and_clean_refuse_sort_options_from_cli() {
    for command in ["undo", "clean"] {
        let sb = sorted_with_journal();
        let before = (sb.src_tree(), sb.dest_tree());
        for args in [
            &["--rule", "x", "Y"][..],
            &["--source", "s"][..],
            &["--compress"][..],
            &["--exclude", "x"][..],
            &["SRC", "DEST"][..],
            &["--completions", "bash"][..],
        ] {
            let out = run_cmd_config(&sb, command, r#","journal":"run.jsonl""#, args);
            assert_eq!(code(&out), 2, "{command} {args:?}: {}", stderr(&out));
            assert!(
                stderr(&out).contains("n'est pas utilisable avec command")
                    || stderr(&out).contains("ne peut pas être combinée avec --config"),
                "{command} {args:?}: {}",
                stderr(&out)
            );
            assert_eq!((sb.src_tree(), sb.dest_tree()), before);
        }
    }
}
