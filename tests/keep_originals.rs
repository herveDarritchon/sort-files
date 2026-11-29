//! `--compress --keep-originals` et annulation des conversions par `undo`.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn tools() -> bool {
    let ok = tool_available("cwebp", "-version") && tool_available("ffmpeg", "-version");
    if !ok {
        eprintln!("SKIP : cwebp/ffmpeg absents");
    }
    ok
}

fn png(sb: &Sandbox, name: &str) {
    let ok = Command::new("ffmpeg")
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
        .arg(sb.src.join(name))
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

fn journal(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("run.jsonl")
}

fn convert(sb: &Sandbox, extra: &[&str]) -> std::process::Output {
    let j = journal(sb);
    sb.run(
        &[
            &["-c", "-r", "p", "I", "--journal", j.to_str().unwrap()][..],
            extra,
        ]
        .concat(),
    )
}

fn undo(sb: &Sandbox, args: &[&str]) -> std::process::Output {
    run_in(sb.tmp.path(), &[&["undo"][..], args].concat())
}

#[test]
fn keep_originals_requires_compress() {
    // Toujours exécuté : pas d'outil nécessaire (rejeté au parsing).
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = sb.run(&["-r", "txt", "T", "--keep-originals"]);
    assert_eq!(code(&out), 2);
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
}

#[test]
fn original_stays_and_converted_is_created_with_no_saving() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    let before = fs::read(sb.src.join("p.png")).unwrap();
    let out = convert(&sb, &["--keep-originals"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(fs::read(sb.src.join("p.png")).unwrap(), before);
    assert!(sb.dest.join("I/p.webp").exists());
    let o = stdout(&out);
    assert!(o.contains("original conservé"), "{o}");
    assert!(o.contains("aucun (originaux conservés)"), "{o}");
}

#[test]
fn report_shows_zero_saving() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    let rep = sb.tmp.path().join("rep.json");
    let out = convert(
        &sb,
        &["--keep-originals", "--report", rep.to_str().unwrap()],
    );
    assert_eq!(code(&out), 0);
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(rep).unwrap()).unwrap();
    assert_eq!(v["totaux"]["octets_economises"], 0);
    assert_eq!(v["totaux"]["originaux_conserves"], 1);
    assert_eq!(v["totaux"]["convertis"], 1);
}

#[test]
fn without_option_original_is_deleted_and_saving_reported() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    let rep = sb.tmp.path().join("rep.json");
    let out = convert(&sb, &["--report", rep.to_str().unwrap()]);
    assert_eq!(code(&out), 0);
    assert!(!sb.src.join("p.png").exists());
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(rep).unwrap()).unwrap();
    assert!(v["totaux"]["octets_economises"].as_u64().unwrap() > 0);
    assert_eq!(v["totaux"]["originaux_conserves"], 0);
    assert!(!stdout(&out).contains("original conservé"));
}

#[test]
fn undo_removes_converted_and_keeps_original() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    let j = journal(&sb);
    assert_eq!(code(&convert(&sb, &["--keep-originals"])), 0);
    let dry = undo(&sb, &["-n", j.to_str().unwrap()]);
    assert_eq!(code(&dry), 0, "{}{}", stdout(&dry), stderr(&dry));
    assert!(sb.dest.join("I/p.webp").exists());
    assert!(stdout(&dry).contains("1 convertis à retirer"));
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(!sb.dest.join("I/p.webp").exists());
    assert!(sb.src.join("p.png").exists());
    assert!(stdout(&out).contains("1 convertis retirés"));
}

#[test]
fn undo_refuses_when_original_or_converted_changed() {
    if !tools() {
        return;
    }
    for case in [
        "original_modified",
        "original_missing",
        "converted_modified",
    ] {
        let sb = sandbox();
        png(&sb, "p.png");
        let j = journal(&sb);
        assert_eq!(code(&convert(&sb, &["--keep-originals"])), 0);
        match case {
            "original_modified" => fs::write(sb.src.join("p.png"), "changed").unwrap(),
            "original_missing" => fs::remove_file(sb.src.join("p.png")).unwrap(),
            _ => fs::write(sb.dest.join("I/p.webp"), "changed").unwrap(),
        }
        let out = undo(&sb, &[j.to_str().unwrap()]);
        assert_eq!(code(&out), 1, "{case}");
        assert!(
            sb.dest.join("I/p.webp").exists(),
            "{case}: cible supprimée à tort"
        );
    }
}

#[test]
fn old_conversion_without_kept_original_stays_not_undoable() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    let j = journal(&sb);
    assert_eq!(code(&convert(&sb, &[])), 0);
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("[NON ANNULABLE]"));
    assert!(sb.dest.join("I/p.webp").exists());
}
