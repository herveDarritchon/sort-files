//! Compression audio (`--compress --audio-*`) : Opus/Ogg, remuxage, sécurité des originaux.
//! Médias synthétiques générés par ffmpeg ; ignorés proprement si les outils manquent.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tools_or_skip() -> bool {
    let encoders = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("libopus"))
        .unwrap_or(false);
    let ok = tool_available("cwebp", "-version")
        && tool_available("ffmpeg", "-version")
        && tool_available("ffprobe", "-version")
        && encoders;
    if !ok {
        eprintln!("SKIP : cwebp, ffmpeg (libopus) et/ou ffprobe absents du PATH");
    }
    ok
}

/// Génère 3 s de bruit rose stéréo ; `codec_args` choisit le format de sortie.
fn synth(out: &Path, codec_args: &[&str]) {
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    let st = Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "anoisesrc=d=3:c=pink:r=48000:a=0.3"])
        .args(["-ac", "2"])
        .args(codec_args)
        .arg(out)
        .status()
        .expect("ffmpeg");
    assert!(st.success(), "génération de {}", out.display());
}

/// Opus à débit constant `kbps`, dans le conteneur déduit de l'extension.
fn gen_opus(out: &Path, kbps: u32) {
    synth(
        out,
        &[
            "-c:a",
            "libopus",
            "-vbr",
            "off",
            "-b:a",
            &format!("{kbps}k"),
            "-f",
            "ogg",
        ],
    );
}

struct Probe {
    codec: String,
    container: String,
    duration: f64,
}

fn probe(path: &Path) -> Probe {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0"])
        .args([
            "-show_entries",
            "stream=codec_name:format=format_name,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .expect("ffprobe");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json ffprobe");
    Probe {
        codec: v["streams"][0]["codec_name"].as_str().unwrap().into(),
        container: v["format"]["format_name"].as_str().unwrap().into(),
        duration: v["format"]["duration"].as_str().unwrap().parse().unwrap(),
    }
}

fn size(p: &Path) -> u64 {
    fs::metadata(p).unwrap().len()
}

fn report_path(sb: &Sandbox) -> PathBuf {
    sb.tmp.path().join("report.json")
}

fn report(sb: &Sandbox) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(report_path(sb)).unwrap()).unwrap()
}

/// Options audio du cas d'usage principal : 32 kbit/s CBR, effort maximal, stéréo.
const LOW: [&str; 8] = [
    "--audio-bitrate",
    "32k",
    "--audio-vbr",
    "off",
    "--audio-compression-level",
    "10",
    "--audio-channels",
    "2",
];

fn run_audio(sb: &Sandbox, pattern: &str, extra: &[&str]) -> std::process::Output {
    let rep = report_path(sb);
    let mut args = vec![
        "--name-only",
        "--ignore-case",
        "-r",
        pattern,
        "M",
        "-c",
        "--report",
        rep.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    sb.run(&args)
}

#[test]
fn opus_becomes_smaller_ogg_with_opus_codec_and_same_duration() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    let src = sb.src.join("a.opus");
    gen_opus(&src, 192);
    let before = size(&src);
    let src_probe = probe(&src);
    let out = run_audio(&sb, r"\.opus$", &LOW);
    assert_eq!(code(&out), 0, "{} {}", stdout(&out), stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["M/", "M/a.ogg"]));
    assert!(
        sb.src_tree().is_empty(),
        "original supprimé après validation"
    );
    let dst = sb.dest.join("M/a.ogg");
    let p = probe(&dst);
    assert_eq!((p.codec.as_str(), p.container.as_str()), ("opus", "ogg"));
    assert!((p.duration - src_probe.duration).abs() < 0.1);
    assert!(size(&dst) * 3 < before, "{} vs {before}", size(&dst));
    let r = report(&sb);
    assert_eq!(r["audio"]["reencodes"], 1);
    assert_eq!(r["audio"]["debit_cible_kbps"], 32);
    assert_eq!(r["audio"]["vbr"], "off");
    assert_eq!(r["audio"]["niveau_compression"], 10);
    assert_eq!(r["audio"]["octets_avant"].as_u64(), Some(before));
    assert_eq!(r["audio"]["octets_apres"].as_u64(), Some(size(&dst)));
    assert_eq!(r["audio"]["codec"], "opus");
    assert_eq!(r["audio"]["conteneur"], "ogg");
}

#[test]
fn ogg_is_recompressed_and_uppercase_extension_is_handled() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    let src = sb.src.join("PISTE.OGG");
    gen_opus(&src, 192);
    let before = size(&src);
    let out = run_audio(&sb, r"\.ogg$", &LOW);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    // Le nom converti garde sa casse d'origine pour le stem, extension `.ogg`.
    let produced = sb.dest.join("M/PISTE.ogg");
    assert!(produced.exists(), "{:?}", sb.dest_tree());
    assert!(size(&produced) * 3 < before);
    assert_eq!(probe(&produced).codec, "opus");
}

#[test]
fn wav_flac_and_mp3_become_opus_ogg() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    synth(&sb.src.join("w.wav"), &[]);
    synth(&sb.src.join("f.flac"), &["-c:a", "flac"]);
    let mut expected = vec!["M/", "M/w.ogg", "M/f.ogg"];
    let mp3 = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("libmp3lame"))
        .unwrap_or(false);
    if mp3 {
        synth(
            &sb.src.join("m.mp3"),
            &["-c:a", "libmp3lame", "-b:a", "128k"],
        );
        expected.push("M/m.ogg");
    }
    let out = run_audio(&sb, r"\.(wav|flac|mp3)$", &LOW);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(sb.dest_tree(), set(&expected));
    for name in ["w", "f", "m"] {
        let p = sb.dest.join(format!("M/{name}.ogg"));
        if p.exists() {
            let pr = probe(&p);
            assert_eq!((pr.codec.as_str(), pr.container.as_str()), ("opus", "ogg"));
            assert!((pr.duration - 3.0).abs() < 0.15, "{}", pr.duration);
        }
    }
}

#[test]
fn already_low_bitrate_opus_is_remuxed_without_reencoding() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    let src = sb.src.join("a.opus");
    gen_opus(&src, 32);
    let before = size(&src);
    let out = run_audio(&sb, r"\.opus$", &["--audio-bitrate", "64k"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(
        stdout(&out).contains("remux sans perte"),
        "{}",
        stdout(&out)
    );
    let dst = sb.dest.join("M/a.ogg");
    assert_eq!(probe(&dst).codec, "opus");
    assert!(size(&dst) * 100 <= before * 101);
    let r = report(&sb);
    assert_eq!(
        (
            r["audio"]["remuxes"].as_u64(),
            r["audio"]["reencodes"].as_u64()
        ),
        (Some(1), Some(0))
    );
}

#[test]
fn already_optimal_ogg_is_moved_untouched() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    let src = sb.src.join("a.ogg");
    gen_opus(&src, 32);
    let bytes = fs::read(&src).unwrap();
    let out = run_audio(&sb, r"\.ogg$", &["--audio-bitrate", "64k"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(fs::read(sb.dest.join("M/a.ogg")).unwrap(), bytes);
    assert!(sb.src_tree().is_empty());
    let r = report(&sb);
    assert_eq!(r["audio"]["deja_optimises"], 1);
    assert_eq!(r["audio"]["reencodes"], 0);
    assert_eq!(r["audio"]["octets_economises"], 0);
}

#[test]
fn bigger_result_keeps_original_with_warning() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    // WAV mono 8 kHz : minuscule, un Opus à 192 kbit/s CBR serait plus gros.
    synth(
        &sb.src.join("tiny.wav"),
        &["-ar", "8000", "-ac", "1", "-t", "1"],
    );
    let before = fs::read(sb.src.join("tiny.wav")).unwrap();
    let out = run_audio(&sb, r"\.wav$", &["--audio-vbr", "off"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(stderr(&out).contains("[AVERTISSEMENT]"), "{}", stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["M/", "M/tiny.wav"]));
    assert_eq!(fs::read(sb.dest.join("M/tiny.wav")).unwrap(), before);
    assert_eq!(report(&sb)["audio"]["deplaces_tels_quels"], 1);
}

#[test]
fn corrupted_audio_is_an_error_and_leaves_no_trace() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    sb.file("bad.mp3", "ceci n'est pas de l'audio");
    sb.file("bad.opus", "pas de l'opus non plus");
    let out = run_audio(&sb, r"\.(mp3|opus)$", &LOW);
    assert_eq!(code(&out), 1, "{}", stdout(&out));
    assert!(stderr(&out).contains("[ERREUR]"));
    assert_eq!(sb.src_tree(), set(&["bad.mp3", "bad.opus"]));
    assert!(
        !sb.dest_tree().iter().any(|p| p.contains("sortfiles-tmp")),
        "{:?}",
        sb.dest_tree()
    );
    assert_eq!(report(&sb)["audio"]["erreurs"], 2);
}

#[cfg(unix)]
#[test]
fn ffmpeg_failure_is_reported_and_original_kept() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    gen_opus(&sb.src.join("a.opus"), 192);
    let bin = sb.tmp.path().join("fakebin");
    fs::create_dir_all(&bin).unwrap();
    for tool in ["cwebp", "ffprobe"] {
        let real = which(tool);
        symlink(real, bin.join(tool)).unwrap();
    }
    let fake = bin.join("ffmpeg");
    fs::write(
        &fake,
        "#!/bin/sh\n[ \"$1\" = \"-version\" ] && exit 0\necho 'boom libopus' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let rep = report_path(&sb);
    let out = Command::new(env!("CARGO_BIN_EXE_sort-files"))
        .args([
            "-s",
            sb.src.to_str().unwrap(),
            "-d",
            sb.dest.to_str().unwrap(),
        ])
        .args([
            "-r",
            r"\.opus$",
            "M",
            "-c",
            "--report",
            rep.to_str().unwrap(),
        ])
        .env("PATH", &bin)
        .env("XDG_STATE_HOME", state_home(sb.tmp.path()))
        .current_dir(sb.tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("boom libopus"), "{}", stderr(&out));
    assert_eq!(sb.src_tree(), set(&["a.opus"]));
    assert_eq!(sb.dest_tree(), set(&["M/"]));
}

#[cfg(unix)]
fn which(tool: &str) -> PathBuf {
    std::env::var("PATH")
        .unwrap()
        .split(':')
        .map(|d| Path::new(d).join(tool))
        .find(|p| p.is_file())
        .unwrap_or_else(|| panic!("{tool} introuvable"))
}

#[cfg(unix)]
#[test]
fn missing_ffprobe_stops_before_any_processing() {
    use std::os::unix::fs::symlink;
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    sb.file("a.opus", "x");
    let bin = sb.tmp.path().join("nobin");
    fs::create_dir_all(&bin).unwrap();
    for tool in ["cwebp", "ffmpeg"] {
        symlink(which(tool), bin.join(tool)).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_sort-files"))
        .args([
            "-s",
            sb.src.to_str().unwrap(),
            "-d",
            sb.dest.to_str().unwrap(),
        ])
        .args(["-r", r"\.opus$", "M", "-c"])
        .env("PATH", &bin)
        .current_dir(sb.tmp.path())
        .output()
        .unwrap();
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("ffprobe"), "{}", stderr(&out));
    assert_eq!(sb.src_tree(), set(&["a.opus"]));
}

#[test]
fn dry_run_touches_nothing_and_reports_no_sizes() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    gen_opus(&sb.src.join("a.opus"), 192);
    let before = sb.src_tree();
    let out = run_audio(
        &sb,
        r"\.opus$",
        &[&LOW[..], &["-n", "--keep-originals"]].concat(),
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(stdout(&out).contains("(converti, original conservé)"));
    assert_eq!(sb.src_tree(), before);
    assert!(sb.dest_tree().is_empty(), "{:?}", sb.dest_tree());
    let r = report(&sb);
    assert_eq!(r["audio"]["detectes"], 1);
    assert!(r["audio"]["octets_apres"].is_null() && r["audio"]["reduction_pct"].is_null());
}

#[test]
fn keep_originals_journal_undo_and_clean() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    let src = sb.src.join("a.opus");
    gen_opus(&src, 192);
    let j = sb.tmp.path().join("j.jsonl");
    let jp = j.to_str().unwrap();
    let out = run_audio(
        &sb,
        r"\.opus$",
        &[&LOW[..], &["--keep-originals", "--journal", jp]].concat(),
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(src.exists() && sb.dest.join("M/a.ogg").exists());
    let r = report(&sb);
    assert_eq!(r["audio"]["octets_disque_economises"], 0);
    assert!(r["audio"]["reduction_pct"].as_f64().unwrap() > 50.0);
    assert!(
        fs::read_to_string(&j)
            .unwrap()
            .contains(r#""debit_bps":32000"#)
    );
    // Annulation : le converti disparaît, l'original reste.
    let out = run_in(sb.tmp.path(), &["undo", jp]);
    assert_eq!(code(&out), 0, "{} {}", stdout(&out), stderr(&out));
    assert!(src.exists() && !sb.dest.join("M/a.ogg").exists());
    // Nouveau tri puis clean : l'original n'est supprimé qu'une fois le converti validé.
    let j2 = sb.tmp.path().join("j2.jsonl");
    let rep2 = sb.tmp.path().join("r2.json");
    let out = sb.run(&[
        "-r",
        r"\.opus$",
        "M",
        "-c",
        "--keep-originals",
        "--audio-bitrate",
        "32k",
        "--journal",
        j2.to_str().unwrap(),
        "--report",
        rep2.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let out = run_in(sb.tmp.path(), &["clean", j2.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{} {}", stdout(&out), stderr(&out));
    assert!(!src.exists() && sb.dest.join("M/a.ogg").exists());
}

#[test]
fn conflict_policies_are_respected() {
    if !tools_or_skip() {
        return;
    }
    // skip : la source reste, la cible existante n'est pas touchée.
    let sb = sandbox();
    gen_opus(&sb.src.join("a.opus"), 192);
    sb.file("../dest/M/a.ogg", "existant");
    let out = run_audio(&sb, r"\.opus$", &LOW);
    assert_eq!(code(&out), 1);
    assert_eq!(sb.src_tree(), set(&["a.opus"]));
    assert_eq!(
        fs::read_to_string(sb.dest.join("M/a.ogg")).unwrap(),
        "existant"
    );
    assert_eq!(report(&sb)["audio"]["ignores"], 1);

    // rename : suffixe libre, aucun écrasement.
    let sb = sandbox();
    gen_opus(&sb.src.join("a.opus"), 192);
    sb.file("../dest/M/a.ogg", "existant");
    let out = run_audio(
        &sb,
        r"\.opus$",
        &[&LOW[..], &["--on-conflict", "rename"]].concat(),
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(
        fs::read_to_string(sb.dest.join("M/a.ogg")).unwrap(),
        "existant"
    );
    assert_eq!(probe(&sb.dest.join("M/a-1.ogg")).codec, "opus");

    // overwrite-older : cible plus ancienne remplacée (sauvegardée), journal requis.
    let sb = sandbox();
    gen_opus(&sb.src.join("a.opus"), 192);
    sb.file("../dest/M/a.ogg", "ancien");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
    fs::File::options()
        .write(true)
        .open(sb.dest.join("M/a.ogg"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let out = run_audio(
        &sb,
        r"\.opus$",
        &[&LOW[..], &["--on-conflict", "overwrite-older"]].concat(),
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(probe(&sb.dest.join("M/a.ogg")).codec, "opus");
}

#[test]
fn tree_flat_and_exclude_are_respected() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    gen_opus(&sb.src.join("sub/a.opus"), 192);
    gen_opus(&sb.src.join("skip/b.opus"), 192);
    let out = run_audio(
        &sb,
        r"\.opus$",
        &[&LOW[..], &["--exclude", "^skip/"]].concat(),
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["M/", "M/sub/", "M/sub/a.ogg"]));
    assert!(sb.src.join("skip/b.opus").exists());

    let sb = sandbox();
    gen_opus(&sb.src.join("sub/a.opus"), 192);
    let out = run_audio(&sb, r"\.opus$", &[&LOW[..], &["--flat"]].concat());
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(sb.dest_tree(), set(&["M/", "M/a.ogg"]));
}

#[test]
fn images_and_other_files_are_unaffected_by_audio_options() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    sb.file("notes.txt", "texte");
    gen_opus(&sb.src.join("a.opus"), 192);
    Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .args(["testsrc=size=64x64:rate=1", "-frames:v", "1"])
        .arg(sb.src.join("img.png"))
        .status()
        .unwrap();
    let out = run_audio(&sb, r"\.(txt|opus|png)$", &LOW);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(
        sb.dest_tree(),
        set(&["M/", "M/notes.txt", "M/a.ogg", "M/img.webp"])
    );
    assert_eq!(
        fs::read_to_string(sb.dest.join("M/notes.txt")).unwrap(),
        "texte"
    );
}

#[test]
fn dashboard_shows_audio_summary() {
    if !tools_or_skip() {
        return;
    }
    let sb = sandbox();
    gen_opus(&sb.src.join("a.opus"), 192);
    let out = run_audio(&sb, r"\.opus$", &[&LOW[..], &["--dashboard"]].concat());
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let o = stdout(&out);
    for needle in [
        "COMPRESSION AUDIO",
        "Fichiers réencodés",
        "Débit cible",
        "32 kbit/s",
        "Opus · Ogg",
    ] {
        assert!(o.contains(needle), "{needle} absent de :\n{o}");
    }
}
