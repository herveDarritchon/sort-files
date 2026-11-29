//! Journal d'exécution : `--journal`, emplacement par défaut, contenu, robustesse.

mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

fn lines(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).expect("ligne JSON valide"))
        .collect()
}

fn jpath(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("run.jsonl")
}

fn sha(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn real_run_writes_header_operations_and_end() {
    let sb = sandbox();
    sb.file("a.txt", "alpha").file("sub/b.txt", "beta");
    let j = jpath(&sb);
    let out = sb.run(&["-r", "txt", "T", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert!(stdout(&out).contains("Journal écrit :"));
    let l = lines(&j);
    assert_eq!(l.len(), 4);
    assert_eq!(l[0]["type"], "debut");
    assert_eq!(l[0]["version"], 1);
    assert!(l[0]["horodatage"].as_str().unwrap().ends_with('Z'));
    assert_eq!(l[3]["type"], "fin");
    assert_eq!(l[3]["totaux"]["deplaces"], 2);
    for op in &l[1..3] {
        assert_eq!(op["type"], "operation");
        assert_eq!(op["operation"], "deplace");
        assert_eq!(op["resultat"], "ok");
        assert_eq!(op["reversible"], true);
        assert_eq!(op["empreinte_source"], op["empreinte_cible"]);
    }
}

#[test]
fn journal_is_enough_to_reverse_every_move() {
    let sb = sandbox();
    sb.file("a.txt", "alpha").file("sub/b.txt", "beta");
    let before = sb.src_tree();
    let j = jpath(&sb);
    let out = sb.run(&["-r", "txt", "T", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0);
    for op in lines(&j).iter().filter(|v| v["type"] == "operation") {
        let (src, dst) = (
            PathBuf::from(op["source"].as_str().unwrap()),
            PathBuf::from(op["cible"].as_str().unwrap()),
        );
        assert!(src.is_absolute() && dst.is_absolute());
        assert_eq!(sha(&dst), op["empreinte_cible"].as_str().unwrap());
        assert_eq!(fs::metadata(&dst).unwrap().len(), op["taille_cible"]);
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::rename(&dst, &src).unwrap();
    }
    let files_only = |t: std::collections::BTreeSet<String>| -> std::collections::BTreeSet<String> {
        t.into_iter().filter(|p| !p.ends_with('/')).collect()
    };
    assert_eq!(files_only(sb.src_tree()), files_only(before));
}

#[test]
fn dry_run_creates_no_journal() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = sb.run(&["-n", "-r", "txt", "T"]);
    assert_eq!(code(&out), 0);
    assert!(!state_home(sb.tmp.path()).exists());
    assert!(!stdout(&out).contains("Journal écrit"));
    let j = jpath(&sb);
    let out = sb.run(&["-n", "-r", "txt", "T", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0);
    assert!(!j.exists());
}

#[test]
fn default_location_and_timestamped_name() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let out = sb.run(&["-r", "txt", "T"]);
    assert_eq!(code(&out), 0);
    let dir = state_home(sb.tmp.path()).join("sort-files/journals");
    let files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].starts_with("sortfiles-") && files[0].ends_with(".jsonl"));
}

#[test]
fn refused_paths_exit_2_and_move_nothing() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let existing = sb.tmp.path().join("exists.jsonl");
    fs::write(&existing, "keep").unwrap();
    for bad in [
        existing.to_str().unwrap().to_string(),
        sb.src.join("j.jsonl").to_str().unwrap().to_string(),
        sb.tmp
            .path()
            .join("nope/j.jsonl")
            .to_str()
            .unwrap()
            .to_string(),
    ] {
        let out = sb.run(&["-r", "txt", "T", "--journal", &bad]);
        assert_eq!(code(&out), 2, "{bad}: {}", stderr(&out));
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
    }
    assert_eq!(fs::read_to_string(&existing).unwrap(), "keep");
}

#[test]
fn rename_records_effective_target() {
    let sb = sandbox();
    sb.file("a.txt", "new");
    write(&sb.dest.join("T/a.txt"), b"old");
    let j = jpath(&sb);
    let out = sb.run(&[
        "-r",
        "txt",
        "T",
        "--on-conflict",
        "rename",
        "--journal",
        j.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0);
    let op = &lines(&j)[1];
    assert!(op["cible"].as_str().unwrap().ends_with("T/a-1.txt"));
    assert_eq!(op["renomme"], true);
}

#[test]
fn conflicts_are_counted_but_not_journaled() {
    let sb = sandbox();
    sb.file("a.txt", "new");
    write(&sb.dest.join("T/a.txt"), b"old");
    let j = jpath(&sb);
    let out = sb.run(&["-r", "txt", "T", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 1);
    let l = lines(&j);
    assert_eq!(l.len(), 2);
    assert_eq!(l[1]["type"], "fin");
    assert_eq!(l[1]["totaux"]["conflits"], 1);
}

#[test]
fn json_format_keeps_stdout_clean() {
    let sb = sandbox();
    sb.file("a.txt", "x");
    let j = jpath(&sb);
    let out = sb.run(&[
        "-r",
        "txt",
        "T",
        "--format",
        "json",
        "--journal",
        j.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0);
    for l in stdout(&out).lines() {
        serde_json::from_str::<Value>(l).expect("stdout = JSON uniquement");
    }
    assert!(stderr(&out).contains("Journal écrit"));
}

#[test]
fn compress_is_journaled_as_non_reversible() {
    if !tool_available("cwebp", "-version") || !tool_available("ffmpeg", "-version") {
        eprintln!("SKIP : cwebp/ffmpeg absents");
        return;
    }
    let sb = sandbox();
    let png = std::process::Command::new("ffmpeg")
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
        .unwrap();
    assert!(png.success());
    let j = jpath(&sb);
    let out = sb.run(&["-c", "-r", "p", "I", "--journal", j.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}{}", stdout(&out), stderr(&out));
    let op = lines(&j)
        .into_iter()
        .find(|v| v["type"] == "operation")
        .unwrap();
    assert_eq!(op["operation"], "converti");
    assert_eq!(op["reversible"], false);
    assert_ne!(op["empreinte_source"], op["empreinte_cible"]);
}
