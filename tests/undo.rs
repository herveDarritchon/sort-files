//! `sort-files undo` : annulation d'un tri à partir du journal.

mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn journal(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("run.jsonl")
}

fn sort(sb: &Sandbox, extra: &[&str]) -> PathBuf {
    let j = journal(sb);
    let out = sb.run(
        &[
            &["-r", "txt", "T", "--journal", j.to_str().unwrap()][..],
            extra,
        ]
        .concat(),
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    j
}

fn undo(sb: &Sandbox, args: &[&str]) -> std::process::Output {
    run_in(sb.tmp.path(), &[&["undo"][..], args].concat())
}

#[test]
fn roundtrip_restores_files_and_recreates_folders() {
    let sb = sandbox();
    sb.file("a.txt", "alpha").file("sub/deep/b.txt", "beta");
    let before = sb.src_tree();
    let j = sort(&sb, &[]);
    // Le tri a supprimé les dossiers vidés.
    assert_eq!(sb.src_tree(), set(&[]));
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), before);
    assert_eq!(
        fs::read_to_string(sb.src.join("sub/deep/b.txt")).unwrap(),
        "beta"
    );
    assert_eq!(
        sb.dest_tree(),
        set(&["T/"])
            .into_iter()
            .chain(set(&["T/sub/", "T/sub/deep/"]))
            .collect()
    );
    let b = stdout(&out);
    assert!(
        b.contains("2 restaurés") && b.contains("2 dossiers recréés"),
        "{b}"
    );
}

#[test]
fn defaults_to_most_recent_journal() {
    let sb = sandbox();
    sb.file("a.txt", "one");
    let out = sb.run(&["-r", "txt", "T"]);
    assert_eq!(code(&out), 0);
    std::thread::sleep(std::time::Duration::from_millis(50));
    sb.file("b.txt", "two");
    let out = sb.run(&["-r", "txt", "T"]);
    assert_eq!(code(&out), 0);
    let out = undo(&sb, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&["b.txt"]));
    assert!(sb.dest.join("T/a.txt").exists());
}

#[test]
fn modified_or_missing_files_are_untouched_and_reported() {
    let sb = sandbox();
    sb.file("a.txt", "alpha")
        .file("b.txt", "beta")
        .file("c.txt", "gamma");
    let j = sort(&sb, &[]);
    fs::write(sb.dest.join("T/a.txt"), "CHANGED").unwrap();
    fs::remove_file(sb.dest.join("T/b.txt")).unwrap();
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    assert_eq!(sb.src_tree(), set(&["c.txt"]));
    assert_eq!(
        fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(),
        "CHANGED"
    );
    let (o, e) = (stdout(&out), stderr(&out));
    assert!(e.contains("[MODIFIE]") && e.contains("[ABSENT]"), "{e}");
    assert!(o.contains("1 restaurés, 1 absents, 1 modifiés"), "{o}");
}

#[test]
fn never_overwrites_existing_source() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let j = sort(&sb, &[]);
    sb.file("a.txt", "newcomer");
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("[CONFLIT]"));
    assert_eq!(
        fs::read_to_string(sb.src.join("a.txt")).unwrap(),
        "newcomer"
    );
    assert!(sb.dest.join("T/a.txt").exists());
}

#[test]
fn dry_run_changes_nothing() {
    let sb = sandbox();
    sb.file("sub/a.txt", "alpha");
    let j = sort(&sb, &[]);
    let (s, d) = (sb.src_tree(), sb.dest_tree());
    let out = undo(&sb, &["-n", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!((sb.src_tree(), sb.dest_tree()), (s, d));
    let o = stdout(&out);
    assert!(
        o.contains("[DRY-RUN]")
            && o.contains("1 restaurations prévues")
            && o.contains("1 dossiers à recréer"),
        "{o}"
    );
}

#[test]
fn conversion_is_reported_as_not_undoable() {
    if !tool_available("cwebp", "-version") || !tool_available("ffmpeg", "-version") {
        eprintln!("SKIP : cwebp/ffmpeg absents");
        return;
    }
    let sb = sandbox();
    let ok = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "quiet",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=256x256",
            "-frames:v",
            "1",
        ])
        .arg(sb.src.join("p.png"))
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let j = journal(&sb);
    let out = sb.run(&["-c", "-r", "p", "I", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0);
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("[NON ANNULABLE]"), "{}", stderr(&out));
    assert!(!sb.src.join("p.png").exists());
    assert!(sb.dest.join("I/p.webp").exists());
}

#[test]
fn invalid_journals_exit_2() {
    let sb = sandbox();
    let missing = undo(&sb, &["nope.jsonl"]);
    assert_eq!(code(&missing), 2);
    let none = undo(&sb, &[]); // aucun journal dans le dossier d'état
    assert_eq!(code(&none), 2);
    let bad = sb.tmp.path().join("bad.jsonl");
    fs::write(
        &bad,
        "{\"type\":\"debut\",\"version\":1}\nnot json\n{\"type\":\"fin\"}\n",
    )
    .unwrap();
    assert_eq!(code(&undo(&sb, &[bad.to_str().unwrap()])), 2);
}

#[test]
fn truncated_last_line_is_ignored() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let j = sort(&sb, &[]);
    let mut text = fs::read_to_string(&j).unwrap();
    // Retire la ligne `fin` et ajoute une ligne coupée.
    text = text.lines().take(2).collect::<Vec<_>>().join("\n");
    text.push_str("\n{\"type\":\"oper");
    fs::write(&j, text).unwrap();
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn second_undo_reports_everything_missing() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let j = sort(&sb, &[]);
    assert_eq!(code(&undo(&sb, &[j.to_str().unwrap()])), 0);
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("[ABSENT]"));
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn json_format_one_line_per_file() {
    let sb = sandbox();
    sb.file("a.txt", "alpha").file("b.txt", "beta");
    let j = sort(&sb, &[]);
    fs::remove_file(sb.dest.join("T/b.txt")).unwrap();
    let out = undo(&sb, &[j.to_str().unwrap(), "--format", "json"]);
    assert_eq!(code(&out), 1);
    let mut actions: Vec<String> = stdout(&out)
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).expect("JSON")["action"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    actions.sort();
    assert_eq!(actions, ["absent", "restaure"]);
}

#[test]
fn legacy_syntax_still_works() {
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let out = run_in(
        sb.tmp.path(),
        &[
            "-r",
            "txt",
            "T",
            sb.src.to_str().unwrap(),
            sb.dest.to_str().unwrap(),
        ],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
}
