//! Conflits : `--on-conflict skip|rename`.

mod common;
use common::*;

fn bilan(out: &std::process::Output) -> String {
    stdout(out)
        .lines()
        .find(|l| l.starts_with("Bilan"))
        .unwrap_or_default()
        .to_string()
}

fn prefill(sb: &Sandbox, rel: &str, content: &str) {
    write(&sb.dest.join(rel), content.as_bytes());
}

#[test]
fn skip_is_default_and_keeps_source() {
    let sb = sandbox();
    sb.file("a.txt", "new");
    prefill(&sb, "T/a.txt", "old");
    for extra in [&[][..], &["--on-conflict", "skip"][..]] {
        let out = sb.run(&[&["-r", "txt", "T"][..], extra].concat());
        assert_eq!(code(&out), 1, "{}", stdout(&out));
        assert_eq!(sb.src_tree(), set(&["a.txt"]));
        assert_eq!(sb.dest_tree(), set(&["T/", "T/a.txt"]));
        assert!(bilan(&out).contains("1 conflits"), "{}", bilan(&out));
        assert!(!bilan(&out).contains("renommés"));
    }
}

#[test]
fn rename_takes_first_free_suffix_and_never_overwrites() {
    let sb = sandbox();
    sb.file("a.txt", "new");
    prefill(&sb, "T/a.txt", "old");
    prefill(&sb, "T/a-1.txt", "old1");
    let out = sb.run(&["-r", "txt", "T", "--on-conflict", "rename"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.src_tree(), set(&[]));
    assert_eq!(
        sb.dest_tree(),
        set(&["T/", "T/a.txt", "T/a-1.txt", "T/a-2.txt"])
    );
    assert_eq!(
        std::fs::read_to_string(sb.dest.join("T/a.txt")).unwrap(),
        "old"
    );
    assert_eq!(
        std::fs::read_to_string(sb.dest.join("T/a-1.txt")).unwrap(),
        "old1"
    );
    assert_eq!(
        std::fs::read_to_string(sb.dest.join("T/a-2.txt")).unwrap(),
        "new"
    );
    let b = bilan(&out);
    assert!(
        b.contains("1 fichiers déplacés") && b.ends_with(", 1 renommés."),
        "{b}"
    );
    assert!(stdout(&out).contains("a-2.txt"));
}

#[test]
fn dry_run_shows_renamed_target_and_distinct_names() {
    let sb = sandbox();
    sb.file("x/a.txt", "1").file("y/a.txt", "2");
    prefill(&sb, "T/a.txt", "old");
    let out = sb.run(&["-r", "txt", "T", "--flat", "-n", "--on-conflict", "rename"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    let o = stdout(&out);
    assert!(o.contains("a-1.txt") && o.contains("a-2.txt"), "{o}");
    assert_eq!(sb.src_tree(), set(&["x/", "x/a.txt", "y/", "y/a.txt"]));
    assert_eq!(sb.dest_tree(), set(&["T/", "T/a.txt"]));
    assert!(bilan(&out).ends_with(", 2 renommés."), "{}", bilan(&out));
}

#[test]
fn flat_duplicates_are_all_moved() {
    let sb = sandbox();
    sb.file("x/a.txt", "1")
        .file("y/a.txt", "2")
        .file("a.txt", "3");
    let out = sb.run(&["-r", "txt", "T", "--flat", "--on-conflict", "rename"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(sb.src_tree(), set(&[]));
    assert_eq!(
        sb.dest_tree(),
        set(&["T/", "T/a.txt", "T/a-1.txt", "T/a-2.txt"])
    );
    assert!(bilan(&out).ends_with(", 2 renommés."), "{}", bilan(&out));
}

#[test]
fn report_and_json_lines_count_renamed() {
    let sb = sandbox();
    sb.file("a.txt", "new").file("b.txt", "b");
    prefill(&sb, "T/a.txt", "old");
    let report = sb.tmp.path().join("r.json");
    let out = sb.run(&[
        "-r",
        "txt",
        "T",
        "--on-conflict",
        "rename",
        "--format",
        "json",
        "--report",
        report.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let lines: Vec<serde_json::Value> = stdout(&out)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let renamed: Vec<_> = lines
        .iter()
        .filter(|v| v.get("renomme").is_some())
        .collect();
    assert_eq!(renamed.len(), 1);
    assert!(renamed[0]["cible"].as_str().unwrap().ends_with("a-1.txt"));
    let rep: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(rep["totaux"]["renommes"], 1);
    assert_eq!(rep["totaux"]["conflits"], 0);
    assert_eq!(rep["renommes"].as_array().unwrap().len(), 1);
}

#[test]
fn compress_renames_converted_target() {
    if !(tool_available("cwebp", "-version") && tool_available("ffmpeg", "-version")) {
        eprintln!("SKIP : cwebp et/ou ffmpeg absents du PATH");
        return;
    }
    let sb = sandbox();
    let st = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc=size=128x128:rate=1"])
        .args(["-frames:v", "1"])
        .arg(sb.src.join("photo.png"))
        .status()
        .expect("ffmpeg");
    assert!(st.success());
    prefill(&sb, "T/photo.webp", "old");
    let out = sb.run(&["-r", "png", "T", "--compress", "--on-conflict", "rename"]);
    assert_eq!(code(&out), 0, "{} {}", stdout(&out), stderr(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&["T/", "T/photo.webp", "T/photo-1.webp"])
    );
    assert_eq!(
        std::fs::read_to_string(sb.dest.join("T/photo.webp")).unwrap(),
        "old"
    );
}
