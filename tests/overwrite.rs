//! `--on-conflict overwrite-older` : remplacement d'une cible plus ancienne, sauvegarde, undo.

mod common;
use common::*;
use serde_json::Value;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn set_age(path: &Path, secs_ago: u64) {
    let t = SystemTime::now() - Duration::from_secs(secs_ago);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn journal(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("run.jsonl")
}

fn backups(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("run.jsonl.backups")
}

fn sort(sb: &Sandbox, extra: &[&str]) -> std::process::Output {
    let j = journal(sb);
    sb.run(
        &[
            &[
                "-r",
                "txt",
                "T",
                "--on-conflict",
                "overwrite-older",
                "--journal",
                j.to_str().unwrap(),
            ][..],
            extra,
        ]
        .concat(),
    )
}

fn undo(sb: &Sandbox, extra: &[&str]) -> std::process::Output {
    let j = journal(sb);
    run_in(
        sb.tmp.path(),
        &[&["undo", j.to_str().unwrap()][..], extra].concat(),
    )
}

/// Source récente `a.txt`="new", cible ancienne `T/a.txt`="old".
fn setup_older(sb: &Sandbox) {
    sb.file("a.txt", "new");
    write(&sb.dest.join("T/a.txt"), b"old");
    set_age(&sb.dest.join("T/a.txt"), 3600);
}

#[test]
fn older_target_is_replaced_and_backed_up() {
    let sb = sandbox();
    setup_older(&sb);
    let out = sort(&sb, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(), "new");
    assert_eq!(sb.src_tree(), set(&[]));
    let files: Vec<_> = fs::read_dir(backups(&sb))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(fs::read_to_string(&files[0]).unwrap(), "old");
    let o = stdout(&out);
    assert!(o.contains("(remplacé)"), "{o}");
    assert!(
        o.contains("1 remplacés") && o.contains("Fichiers remplacés (1)"),
        "{o}"
    );
}

#[test]
fn newer_or_equal_target_is_a_conflict() {
    for (label, age) in [("newer", None), ("equal", Some(()))] {
        let sb = sandbox();
        sb.file("a.txt", "new");
        write(&sb.dest.join("T/a.txt"), b"keep");
        if age.is_some() {
            // Même date que la source.
            let m = fs::metadata(sb.src.join("a.txt"))
                .unwrap()
                .modified()
                .unwrap();
            File::options()
                .write(true)
                .open(sb.dest.join("T/a.txt"))
                .unwrap()
                .set_modified(m)
                .unwrap();
        } else {
            set_age(&sb.src.join("a.txt"), 3600); // source plus ancienne
        }
        let out = sort(&sb, &[]);
        assert_eq!(code(&out), 1, "{label}: {}{}", stdout(&out), stderr(&out));
        assert_eq!(
            fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(),
            "keep",
            "{label}"
        );
        assert_eq!(sb.src_tree(), set(&["a.txt"]), "{label}");
        assert!(!backups(&sb).exists(), "{label}");
    }
}

#[test]
fn dry_run_announces_replacement_and_changes_nothing() {
    let sb = sandbox();
    setup_older(&sb);
    let out = sort(&sb, &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("remplacerait une cible plus ancienne"));
    assert_eq!(fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(), "old");
    assert_eq!(sb.src_tree(), set(&["a.txt"]));
    assert!(!journal(&sb).exists() && !backups(&sb).exists());
}

#[test]
fn undo_restores_source_and_old_target() {
    let sb = sandbox();
    setup_older(&sb);
    assert_eq!(code(&sort(&sb, &[])), 0);
    let out = undo(&sb, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(fs::read_to_string(sb.src.join("a.txt")).unwrap(), "new");
    assert_eq!(fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(), "old");
    assert!(
        stdout(&out).contains("1 anciennes cibles restaurées"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn undo_dry_run_changes_nothing() {
    let sb = sandbox();
    setup_older(&sb);
    assert_eq!(code(&sort(&sb, &[])), 0);
    let out = undo(&sb, &["-n"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("1 anciennes cibles à restaurer"));
    assert_eq!(fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(), "new");
    assert_eq!(sb.src_tree(), set(&[]));
}

#[test]
fn undo_touches_nothing_if_target_modified_or_backup_gone() {
    for case in ["target_modified", "backup_missing", "backup_modified"] {
        let sb = sandbox();
        setup_older(&sb);
        assert_eq!(code(&sort(&sb, &[])), 0);
        let bak = fs::read_dir(backups(&sb))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        match case {
            "target_modified" => fs::write(sb.dest.join("T/a.txt"), "edited").unwrap(),
            "backup_missing" => fs::remove_file(&bak).unwrap(),
            _ => fs::write(&bak, "tampered").unwrap(),
        }
        let out = undo(&sb, &[]);
        assert_eq!(code(&out), 1, "{case}: {}{}", stdout(&out), stderr(&out));
        assert_eq!(sb.src_tree(), set(&[]), "{case}: source restaurée à tort");
        assert!(sb.dest.join("T/a.txt").exists(), "{case}");
    }
}

#[test]
fn report_and_json_count_replacements() {
    let sb = sandbox();
    setup_older(&sb);
    sb.file("b.txt", "fresh"); // pas de conflit : pas de remplacement
    let rep = sb.tmp.path().join("rep.json");
    let out = sort(
        &sb,
        &["--format", "json", "--report", rep.to_str().unwrap()],
    );
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let lines: Vec<Value> = stdout(&out)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let replaced: Vec<_> = lines
        .iter()
        .filter(|l| l.get("remplace").is_some())
        .collect();
    assert_eq!(replaced.len(), 1);
    assert!(replaced[0]["cible"].as_str().unwrap().ends_with("T/a.txt"));
    let v: Value = serde_json::from_str(&fs::read_to_string(rep).unwrap()).unwrap();
    assert_eq!(v["totaux"]["remplaces"], 1);
    assert_eq!(v["remplaces"].as_array().unwrap().len(), 1);
    assert!(
        v["remplaces"][0]["sauvegarde"]
            .as_str()
            .unwrap()
            .contains(".backups")
    );
}

#[test]
fn skip_and_rename_are_unchanged() {
    let sb = sandbox();
    setup_older(&sb);
    let out = sb.run(&["-r", "txt", "T"]);
    assert_eq!(code(&out), 1);
    assert_eq!(fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(), "old");
    let out = sb.run(&["-r", "txt", "T", "--on-conflict", "rename"]);
    assert_eq!(code(&out), 0);
    assert!(!stdout(&out).contains("remplac"));
    assert_eq!(
        fs::read_to_string(sb.dest.join("T/a-1.txt")).unwrap(),
        "new"
    );
}

#[test]
fn compress_replaces_older_converted_target_and_undo_restores_it() {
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
    write(&sb.dest.join("I/p.webp"), b"old-webp");
    set_age(&sb.dest.join("I/p.webp"), 3600);
    let j = journal(&sb);
    let out = sb.run(&[
        "-c",
        "--keep-originals",
        "-r",
        "p",
        "I",
        "--on-conflict",
        "overwrite-older",
        "--journal",
        j.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_ne!(fs::read(sb.dest.join("I/p.webp")).unwrap(), b"old-webp");
    let out = undo(&sb, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert_eq!(fs::read(sb.dest.join("I/p.webp")).unwrap(), b"old-webp");
    assert!(sb.src.join("p.png").exists());
}
