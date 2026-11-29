//! Scénarios `--compress` : ignorés proprement si `cwebp` / `ffmpeg` sont absents.

mod common;
use common::*;
use std::process::Command;

/// `false` (+ message SKIP) si un outil manque : le test se termine sans échec.
fn tools_or_skip() -> bool {
    let ok = tool_available("cwebp", "-version") && tool_available("ffmpeg", "-version");
    if !ok {
        eprintln!("SKIP : cwebp et/ou ffmpeg absents du PATH");
    }
    ok
}

fn ffmpeg(args: &[&str], out: &std::path::Path) {
    let st = Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .expect("ffmpeg");
    assert!(st.success(), "génération du média de test");
}

#[test]
fn compress_without_tools_exits_2() {
    // PATH vidé : indépendant de la machine, toujours exécuté.
    let sb = sandbox();
    sb.file("a.png", "x");
    let out = Command::new(env!("CARGO_BIN_EXE_sort-files"))
        .args([
            "-c",
            "-s",
            sb.src.to_str().unwrap(),
            "-r",
            "a",
            sb.dest.to_str().unwrap(),
        ])
        .env("PATH", "")
        .current_dir(sb.tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&out), 2);
    assert!(String::from_utf8_lossy(&out.stderr).contains("--compress nécessite"));
    assert_eq!(sb.src_tree(), set(&["a.png"]));
}

#[test]
fn compress_converts_image_to_webp_and_audio_to_ogg() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=128x128:rate=1",
            "-frames:v",
            "1",
        ],
        &sb.src.join("img.png"),
    );
    ffmpeg(&["-f", "lavfi", "-i", "sine=d=1"], &sb.src.join("son.wav"));
    let out = sb.run(&["-c", "-r", r"\.(png|wav)$", "Media"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&["Media/", "Media/img.webp", "Media/son.ogg"])
    );
    assert!(sb.src_tree().is_empty());
}

#[test]
fn compress_dry_run_needs_no_tools_and_keeps_files() {
    let sb = sandbox();
    sb.file("a.png", "x");
    let out = sb.run(&["-c", "-n", "-r", "a", "M"]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert!(stdout(&out).contains("a.webp"));
    assert_eq!(sb.src_tree(), set(&["a.png"]));
}
