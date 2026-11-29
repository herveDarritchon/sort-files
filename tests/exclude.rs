//! Exclusions : `--exclude REGEXP` et `.sortignore`.

mod common;
use common::*;

fn bilan(out: &std::process::Output) -> String {
    stdout(out)
        .lines()
        .find(|l| l.starts_with("Bilan"))
        .unwrap_or_default()
        .to_string()
}

#[test]
fn excluded_file_and_dir_stay_untouched_and_are_counted() {
    let sb = sandbox();
    sb.file("a.txt", "x")
        .file("note.tmp", "x")
        .file("archives/old.txt", "x")
        .file("archives/deep/older.txt", "x");
    let out = sb.run(&[
        "-r",
        "txt|tmp",
        "T",
        "--exclude",
        r"\.tmp$",
        "--exclude",
        "^archives$",
    ]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["T/", "T/a.txt"]));
    assert_eq!(
        sb.src_tree(),
        set(&[
            "note.tmp",
            "archives/",
            "archives/old.txt",
            "archives/deep/",
            "archives/deep/older.txt"
        ])
    );
    let b = bilan(&out);
    // Ni non classés, ni lus : 2 éléments exclus (le dossier compte pour 1).
    assert!(b.contains("0 non classés"), "{b}");
    assert!(b.ends_with(", 2 exclus."), "{b}");
}

#[test]
fn sortignore_is_read_and_combined_with_exclude() {
    let sb = sandbox();
    sb.file(".sortignore", "# commentaire\n\n^skip$\n")
        .file("skip/f.txt", "x")
        .file("b.txt", "x")
        .file("c.log", "x");
    let out = sb.run(&["-r", "txt|log", "T", "--exclude", r"\.log$"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.dest_tree(), set(&["T/", "T/b.txt"]));
    assert!(sb.src_tree().contains("skip/f.txt"));
    assert!(sb.src_tree().contains("c.log"));
    assert!(sb.src_tree().contains(".sortignore"));
    assert!(bilan(&out).ends_with(", 2 exclus."), "{}", bilan(&out));
}

#[test]
fn sortignore_alone() {
    let sb = sandbox();
    sb.file(".sortignore", "^x/\n").file("x/f.txt", "x");
    let out = sb.run(&["-r", "txt", "T"]);
    assert_eq!(code(&out), 0);
    assert!(sb.dest_tree().is_empty());
    assert!(bilan(&out).ends_with(", 1 exclus."));
}

#[test]
fn invalid_regex_exits_2_and_moves_nothing() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = sb.run(&["-r", "txt", "T", "--exclude", "("]);
    assert_eq!(code(&out), 2);
    assert_eq!(sb.src_tree(), set(&["a.txt"]));

    sb.file(".sortignore", "ok\n[\n");
    let out = sb.run(&["-r", "txt", "T"]);
    assert_eq!(code(&out), 2);
    assert!(
        stderr(&out).contains("exclusion invalide"),
        "{}",
        stderr(&out)
    );
    assert_eq!(sb.src_tree(), set(&[".sortignore", "a.txt"]));
    assert!(sb.dest_tree().is_empty());
}

#[test]
fn dry_run_counts_exclusions_and_report_has_total() {
    let sb = sandbox();
    sb.file("a.txt", "x").file("b.tmp", "x");
    let report = sb.tmp.path().join("rapport.json");
    let out = sb.run(&[
        "-n",
        "-r",
        "txt|tmp",
        "T",
        "--exclude",
        r"\.tmp$",
        "--report",
        report.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(bilan(&out).ends_with(", 1 exclus."));
    assert_eq!(sb.src_tree(), set(&["a.txt", "b.tmp"]));
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(v["totaux"]["exclus"], 1);
}

#[test]
fn no_exclusion_leaves_summary_unchanged() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = sb.run(&["-r", "txt", "T"]);
    assert!(!bilan(&out).contains("exclus"), "{}", bilan(&out));
}
