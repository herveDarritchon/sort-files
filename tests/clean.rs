//! `sort-files clean` : suppression des originaux conservés (tri en 2 temps).

mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn tools() -> bool {
    let ok = tool_available("cwebp", "-version") && tool_available("ffmpeg", "-version");
    if !ok {
        eprintln!("SKIP : cwebp/ffmpeg absents");
    }
    ok
}

fn png(sb: &Sandbox, rel: &str) {
    let p = sb.src.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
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
        .arg(&p)
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

fn journal(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("run.jsonl")
}

fn convert(sb: &Sandbox, extra: &[&str]) -> Output {
    let j = journal(sb);
    sb.run(
        &[
            &["-c", "-r", "p", "I", "--journal", j.to_str().unwrap()][..],
            extra,
        ]
        .concat(),
    )
}

fn clean(sb: &Sandbox, args: &[&str]) -> Output {
    run_in(sb.tmp.path(), &[&["clean"][..], args].concat())
}

fn undo(sb: &Sandbox, args: &[&str]) -> Output {
    run_in(sb.tmp.path(), &[&["undo"][..], args].concat())
}

#[test]
fn two_step_flow_deletes_originals_and_prunes_empty_dirs() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    png(&sb, "sub/deep/p2.png");
    let out = convert(&sb, &["--keep-originals"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let j = journal(&sb);
    let canon = fs::canonicalize(sb.tmp.path()).unwrap().join("run.jsonl");
    assert!(stdout(&out).contains(&format!("sort-files clean {}", canon.display())));
    assert!(sb.src.join("p.png").exists());

    let dry = clean(&sb, &["-n", j.to_str().unwrap()]);
    assert_eq!(code(&dry), 0, "{}{}", stdout(&dry), stderr(&dry));
    assert!(stdout(&dry).contains("2 originaux à supprimer"));
    assert!(sb.src.join("p.png").exists());

    let out = clean(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("2 originaux supprimés"));
    assert_eq!(sb.src_tree(), set(&[]));
    assert!(sb.src.exists());
    assert!(sb.dest.join("I/p.webp").exists());
    assert!(sb.dest.join("I/sub/deep/p2.webp").exists());
}

#[test]
fn defaults_to_most_recent_journal() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    let out = sb.run(&["-c", "--keep-originals", "-r", "p", "I"]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let out = clean(&sb, &[]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(!sb.src.join("p.png").exists());
}

#[test]
fn anomalies_keep_the_original() {
    if !tools() {
        return;
    }
    for case in [
        "original_modified",
        "converted_missing",
        "converted_modified",
    ] {
        let sb = sandbox();
        png(&sb, "p.png");
        assert_eq!(code(&convert(&sb, &["--keep-originals"])), 0);
        match case {
            "original_modified" => fs::write(sb.src.join("p.png"), "changed").unwrap(),
            "converted_missing" => fs::remove_file(sb.dest.join("I/p.webp")).unwrap(),
            _ => fs::write(sb.dest.join("I/p.webp"), "changed").unwrap(),
        }
        let out = clean(&sb, &[journal(&sb).to_str().unwrap()]);
        assert_eq!(code(&out), 1, "{case}: {}", stderr(&out));
        assert!(
            sb.src.join("p.png").exists(),
            "{case}: original supprimé à tort"
        );
    }
}

#[test]
fn second_clean_is_already_clean() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    assert_eq!(code(&convert(&sb, &["--keep-originals"])), 0);
    let j = journal(&sb);
    assert_eq!(code(&clean(&sb, &[j.to_str().unwrap()])), 0);
    let out = clean(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("[DEJA NETTOYE]"));
    assert!(stdout(&out).contains("1 déjà nettoyés"));
}

#[test]
fn undo_after_clean_keeps_converted() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    assert_eq!(code(&convert(&sb, &["--keep-originals"])), 0);
    let j = journal(&sb);
    assert_eq!(code(&clean(&sb, &[j.to_str().unwrap()])), 0);
    let out = undo(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("[ORIGINAL ABSENT]"));
    assert!(sb.dest.join("I/p.webp").exists());
}

#[test]
fn plain_moves_and_old_conversions_are_ignored() {
    // Sans outil de conversion : déplacements simples seulement.
    let sb = sandbox();
    sb.file("a.txt", "alpha");
    let j = journal(&sb);
    let out = sb.run(&["-r", "txt", "T", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0);
    let out = clean(&sb, &[j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("1 ignorés"));
    assert!(sb.dest.join("T/a.txt").exists());

    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    assert_eq!(code(&convert(&sb, &[])), 0); // sans --keep-originals
    let out = clean(&sb, &[journal(&sb).to_str().unwrap()]);
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).contains("1 ignorés"));
    assert!(sb.dest.join("I/p.webp").exists());
}

#[test]
fn missing_or_invalid_journal_exits_2() {
    let sb = sandbox();
    assert_eq!(code(&clean(&sb, &["nope.jsonl"])), 2);
    assert_eq!(code(&clean(&sb, &[])), 2);
    let bad = sb.tmp.path().join("bad.jsonl");
    fs::write(
        &bad,
        "{\"type\":\"debut\",\"version\":1}\nnot json\n{\"type\":\"fin\"}\n",
    )
    .unwrap();
    assert_eq!(code(&clean(&sb, &[bad.to_str().unwrap()])), 2);
}

#[test]
fn json_format_one_line_per_original() {
    if !tools() {
        return;
    }
    let sb = sandbox();
    png(&sb, "p.png");
    assert_eq!(code(&convert(&sb, &["--keep-originals"])), 0);
    let out = clean(&sb, &[journal(&sb).to_str().unwrap(), "--format", "json"]);
    assert_eq!(code(&out), 0);
    let lines: Vec<Value> = stdout(&out)
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["action"], "supprime");
}
