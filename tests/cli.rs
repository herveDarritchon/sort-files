//! Scénarios de bout en bout : le binaire est lancé sur des arborescences temporaires.

mod common;
use common::*;

// ---------- Tri par règles ----------

#[test]
fn first_matching_rule_wins() {
    let sb = sandbox();
    sb.file("facture_photo.txt", "x")
        .file("photo.txt", "x")
        .file("autre.bin", "x");
    let out = sb.run(&[
        "-r",
        "facture",
        "A",
        "-r",
        "photo",
        "B",
        "--otherwise",
        "Reste",
    ]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    // `facture_photo.txt` matche les deux règles : la première gagne.
    assert_eq!(
        sb.dest_tree(),
        set(&[
            "A/",
            "A/facture_photo.txt",
            "B/",
            "B/photo.txt",
            "Reste/",
            "Reste/autre.bin"
        ])
    );
    assert!(sb.src_tree().is_empty());
}

#[test]
fn negative_rule_selects_non_matching_files() {
    let sb = sandbox();
    sb.file("keep.txt", "x").file("tmp_1.txt", "x");
    let out = sb.run(&["--rule-not", "tmp_", "Utiles"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["Utiles/", "Utiles/keep.txt"]));
    assert_eq!(sb.src_tree(), set(&["tmp_1.txt"]));
}

#[test]
fn unmatched_files_stay_in_place_with_exit_zero() {
    let sb = sandbox();
    sb.file("a.txt", "x").file("b.txt", "x");
    let out = sb.run(&["-r", "^a", "A"]);
    assert_eq!(code(&out), 0);
    assert_eq!(sb.src_tree(), set(&["b.txt"]));
    assert!(stdout(&out).contains("NON CLASSE"));
    assert_eq!(sb.dest_tree(), set(&["A/", "A/a.txt"]));
}

#[test]
fn content_rule_matches_text_but_not_binary() {
    let sb = sandbox();
    sb.file("note.txt", "ligne\nTODO: finir\n");
    common::write(&sb.src.join("bin.dat"), b"TODO\0\0TODO");
    let out = sb.run(&["--content-only", "-r", "^TODO", "Todo"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["Todo/", "Todo/note.txt"]));
    assert_eq!(sb.src_tree(), set(&["bin.dat"]));
}

// ---------- Expressions régulières ----------

#[test]
fn anchored_regex_matches_only_exact_names() {
    let sb = sandbox();
    sb.file("facture_2023.pdf", "x")
        .file("facture_23.pdf", "x")
        .file("facture_2023.pdf.bak", "x");
    let out = sb.run(&["-r", r"^facture_\d{4}\.pdf$", "Factures"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&["Factures/", "Factures/facture_2023.pdf"])
    );
    assert_eq!(
        sb.src_tree(),
        set(&["facture_23.pdf", "facture_2023.pdf.bak"])
    );
}

#[test]
fn alternation_with_ignore_case() {
    let sb = sandbox();
    sb.file("COF2_notes.txt", "x")
        .file("tor2.txt", "x")
        .file("autre.txt", "x");
    let out = sb.run(&["-i", "-r", "cof2|tor2", "JdR"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&["JdR/", "JdR/COF2_notes.txt", "JdR/tor2.txt"])
    );
    assert_eq!(sb.src_tree(), set(&["autre.txt"]));
}

#[test]
fn case_sensitive_by_default() {
    let sb = sandbox();
    sb.file("ABC.txt", "x");
    let out = sb.run(&["-r", "abc", "X"]);
    assert_eq!(code(&out), 0);
    assert_eq!(sb.src_tree(), set(&["ABC.txt"]));
}

#[test]
fn invalid_regex_exits_2_and_moves_nothing() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = sb.run(&["-r", "(", "X"]);
    assert_eq!(code(&out), 2);
    assert!(String::from_utf8_lossy(&out.stderr).contains("Expression régulière invalide"));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
    assert!(sb.dest_tree().is_empty());
}

// ---------- --literal ----------

#[test]
fn literal_treats_metacharacters_as_plain_chars() {
    let sb = sandbox();
    sb.file("a.pdf", "x")
        .file("xpdf", "x")
        .file("v1+2.txt", "x")
        .file("v12.txt", "x")
        .file("f(1).txt", "x")
        .file("f1.txt", "x");
    let out = sb.run(&[
        "--literal",
        "-r",
        ".pdf",
        "Pdf",
        "-r",
        "1+2",
        "Plus",
        "-r",
        "(1)",
        "Par",
    ]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&[
            "Pdf/",
            "Pdf/a.pdf",
            "Plus/",
            "Plus/v1+2.txt",
            "Par/",
            "Par/f(1).txt"
        ])
    );
    assert_eq!(sb.src_tree(), set(&["xpdf", "v12.txt", "f1.txt"]));
}

#[test]
fn literal_rule_not_and_ignore_case() {
    let sb = sandbox();
    sb.file("a.b", "x").file("axb", "x");
    let out = sb.run(&["--literal", "-i", "--rule-not", "A.B", "Autres"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["Autres/", "Autres/axb"]));
}

#[test]
fn literal_gives_same_classification_as_old_substring_matching() {
    let sb = sandbox();
    sb.file("Docs.v2/note.txt", "x")
        .file("rapport (final).txt", "x")
        .file("budget[2024].txt", "x")
        .file("memo.txt", "contient a|b ici")
        .file("autre.txt", "rien");
    let out = sb.run(&[
        "--literal",
        "-r",
        ".v2",
        "V2",
        "-r",
        "(FINAL)",
        "Final",
        "-r",
        "[2024]",
        "Annee",
        "-r",
        "a|b",
        "Alt",
        "--rule-not",
        "memo",
        "Reste",
        "-i",
    ]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&[
            "V2/",
            "V2/Docs.v2/",
            "V2/Docs.v2/note.txt",
            "Final/",
            "Final/rapport (final).txt",
            "Annee/",
            "Annee/budget[2024].txt",
            "Alt/",
            "Alt/memo.txt",
            "Reste/",
            "Reste/autre.txt"
        ])
    );
    assert!(sb.src_tree().is_empty());
}

#[test]
fn without_literal_regex_behavior_unchanged() {
    let sb = sandbox();
    sb.file("a.pdf", "x")
        .file("xpdf", "x")
        .file("f(1).txt", "x");
    let out = sb.run(&["-r", ".pdf", "Pdf"]);
    assert_eq!(code(&out), 0);
    assert_eq!(sb.dest_tree(), set(&["Pdf/", "Pdf/a.pdf", "Pdf/xpdf"]));
    let out = sb.run(&["-r", "(", "X"]);
    assert_eq!(code(&out), 2);
    let out = sb.run(&["--literal", "-r", "(", "X"]);
    assert_eq!(code(&out), 0);
    assert!(sb.dest_tree().contains("X/f(1).txt"));
}

// ---------- Dossier qui entraîne ses fichiers ----------

#[test]
fn matching_directory_name_carries_its_files() {
    let sb = sandbox();
    sb.file("projet_cof2/notes/a.txt", "x")
        .file("projet_cof2/b.txt", "x")
        .file("ailleurs/c.txt", "x");
    let out = sb.run(&["--name-only", "-r", "cof2", "JdR"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&[
            "JdR/",
            "JdR/projet_cof2/",
            "JdR/projet_cof2/b.txt",
            "JdR/projet_cof2/notes/",
            "JdR/projet_cof2/notes/a.txt",
        ])
    );
    assert_eq!(sb.src_tree(), set(&["ailleurs/", "ailleurs/c.txt"]));
}

// ---------- --dry-run ----------

#[test]
fn dry_run_changes_nothing() {
    let sb = sandbox();
    sb.file("a/facture.txt", "x").file("b.txt", "x");
    let before = sb.src_tree();
    let out = sb.run(&["-n", "-r", "facture", "F", "--otherwise", "Reste"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert!(stdout(&out).contains("[DRY-RUN]"));
    assert_eq!(sb.src_tree(), before);
    assert!(
        sb.dest_tree().is_empty(),
        "aucune destination créée en simulation"
    );
}

// ---------- --flat ----------

#[test]
fn default_keeps_subdirectories_and_flat_removes_them() {
    let sb = sandbox();
    sb.file("2023/janvier/facture.pdf", "x");
    assert_eq!(code(&sb.run(&["-r", "facture", "Tree"])), 0);
    assert_eq!(
        sb.dest_tree(),
        set(&[
            "Tree/",
            "Tree/2023/",
            "Tree/2023/janvier/",
            "Tree/2023/janvier/facture.pdf"
        ])
    );

    let sb = sandbox();
    sb.file("2023/janvier/facture.pdf", "x");
    assert_eq!(code(&sb.run(&["--flat", "-r", "facture", "Flat"])), 0);
    assert_eq!(sb.dest_tree(), set(&["Flat/", "Flat/facture.pdf"]));
}

#[test]
fn flat_name_collision_is_a_conflict() {
    let sb = sandbox();
    sb.file("a/f.txt", "un").file("b/f.txt", "deux");
    let out = sb.run(&["--flat", "-r", "f", "Flat"]);
    assert_eq!(code(&out), 1, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["Flat/", "Flat/f.txt"]));
    // Le second fichier reste en place.
    let left = sb.src_tree();
    assert_eq!(
        left.iter().filter(|p| p.ends_with("f.txt")).count(),
        1,
        "{left:?}"
    );
}

// ---------- Fichiers cachés ----------

#[test]
fn hidden_files_and_directories_are_ignored() {
    let sb = sandbox();
    sb.file(".DS_Store", "x")
        .file(".cache/secret.txt", "x")
        .file("visible.txt", "x");
    let out = sb.run(&["-r", ".", "All"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["All/", "All/visible.txt"]));
    assert_eq!(
        sb.src_tree(),
        set(&[".DS_Store", ".cache/", ".cache/secret.txt"])
    );
}

// ---------- Suppression des dossiers vidés ----------

#[test]
fn emptied_source_directories_are_removed() {
    let sb = sandbox();
    sb.file("a/b/c/x.txt", "x");
    let out = sb.run(&["-r", "x", "X"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert!(sb.src_tree().is_empty(), "{:?}", sb.src_tree());
    assert!(sb.src.exists(), "SOURCE elle-même est conservée");
}

#[test]
fn directories_with_remaining_files_or_untouched_stay() {
    let sb = sandbox();
    sb.file("mixte/pris.txt", "x")
        .file("mixte/reste.md", "x")
        .file("cache_seul/.DS_Store", "x");
    std::fs::create_dir_all(sb.src.join("vide_au_depart")).unwrap();
    let out = sb.run(&["-r", r"pris\.txt", "P"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.src_tree(),
        set(&[
            "mixte/",
            "mixte/reste.md",
            "cache_seul/",
            "cache_seul/.DS_Store",
            "vide_au_depart/"
        ])
    );
}

#[test]
fn dry_run_does_not_prune() {
    let sb = sandbox();
    sb.file("d/x.txt", "x");
    assert_eq!(code(&sb.run(&["-n", "-r", "x", "X"])), 0);
    assert_eq!(sb.src_tree(), set(&["d/", "d/x.txt"]));
}

// ---------- Conflits ----------

#[test]
fn existing_target_is_a_conflict_and_nothing_is_overwritten() {
    let sb = sandbox();
    sb.file("a.txt", "source");
    common::write(&sb.dest.join("X/a.txt"), b"existant");
    let out = sb.run(&["-r", "a", "X"]);
    assert_eq!(code(&out), 1, "{}", stdout(&out));
    assert_eq!(
        std::fs::read_to_string(sb.src.join("a.txt")).unwrap(),
        "source"
    );
    assert_eq!(
        std::fs::read_to_string(sb.dest.join("X/a.txt")).unwrap(),
        "existant"
    );
}

// ---------- Arguments / sécurité ----------

#[test]
fn nested_destination_is_refused_before_any_move() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = common::run_in(
        sb.tmp.path(),
        &[
            "-s",
            sb.src.to_str().unwrap(),
            "-r",
            "a",
            sb.src.join("inside").to_str().unwrap(),
        ],
    );
    assert_eq!(code(&out), 2);
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn missing_source_exits_2() {
    let sb = sandbox();
    let out = common::run_in(
        sb.tmp.path(),
        &["-s", "/nonexistent-sortfiles", "-r", "a", "X"],
    );
    assert_eq!(code(&out), 2);
}
