//! Export JSON du rapport d'exécution (`--report FICHIER`).

use crate::cli::Config;
use crate::engine::Stats;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

fn diags(v: &[crate::engine::Diag]) -> Vec<Value> {
    v.iter()
        .map(|d| json!({ "source": d.source, "cible": d.target, "cause": d.cause }))
        .collect()
}

fn diags_renamed(v: &[crate::engine::Diag]) -> Vec<Value> {
    v.iter()
        .map(|d| json!({ "source": d.source, "cible": d.target }))
        .collect()
}

/// Bilan audio (champ additif : `null` hors `--compress`). Tailles `null` en simulation.
fn audio_json(st: &Stats, cfg: &Config) -> Value {
    if !cfg.compress {
        return Value::Null;
    }
    let a = &st.audio;
    let real = !cfg.dry_run;
    let measured = |v: u64| real.then_some(v);
    json!({
        "detectes": a.detected, "reencodes": a.reencoded, "remuxes": a.remuxed,
        "deja_optimises": a.optimal, "deplaces_tels_quels": a.moved,
        "ignores": a.skipped, "erreurs": a.errors,
        "octets_avant": measured(a.bytes_in), "octets_apres": measured(a.bytes_out),
        "octets_economises": measured(a.saved()),
        "reduction_pct": real.then(|| a.reduction_pct()),
        "octets_disque_economises": real.then(|| if cfg.keep_originals { 0 } else { a.saved() }),
        "originaux_conserves": cfg.keep_originals,
        "codec": "opus", "conteneur": "ogg",
        "debit_cible_kbps": cfg.audio.bitrate_bps / 1000,
        "debit_cible_bps": cfg.audio.bitrate_bps,
        "vbr": cfg.audio.vbr.map(|v| v.as_str()),
        "niveau_compression": cfg.audio.compression_level,
        "canaux": cfg.audio.channels,
    })
}

pub fn build(st: &Stats, cfg: &Config, src: &Path, root: &Path) -> Value {
    let secs = st.elapsed_now().as_secs_f64();
    let dests: Vec<Value> = st
        .dests
        .iter()
        .map(|d| {
            json!({
                "dossier": crate::ui::dest_label(&d.dir, root),
                "deplaces": d.moved, "conflits": d.skipped, "erreurs": d.errors,
                "octets_source": d.bytes_in, "octets_finaux": d.bytes_out,
                "convertis": d.converted, "conserves_tels_quels": d.kept_original,
            })
        })
        .collect();
    let by_ext: Vec<Value> = st
        .by_ext
        .iter()
        .map(|(e, x)| json!({ "extension": e, "fichiers": x.count, "octets": x.bytes }))
        .collect();
    let unmatched: Vec<Value> = st
        .unmatched_ext
        .iter()
        .map(|(e, n)| json!({ "extension": e, "fichiers": n }))
        .collect();
    let top: Vec<Value> = st
        .top_savings
        .iter()
        .map(|s| json!({ "fichier": s.path.display().to_string(), "avant": s.before, "apres": s.after }))
        .collect();
    json!({
        "version": 1,
        "mode": if cfg.dry_run { "simulation" } else { "reel" },
        "source": src.display().to_string(),
        "compression": cfg.compress,
        "duree_s": secs,
        "debit_fichiers_par_s": if secs > 0.0 { st.processed as f64 / secs } else { 0.0 },
        "totaux": {
            "analyses": st.processed, "deplaces": st.moved, "non_classes": st.unmatched, "exclus": st.excluded, "renommes": st.renamed, "remplaces": st.replaced,
            "conflits": st.skipped, "erreurs": st.errors,
            "octets_source": st.bytes_in, "octets_finaux": st.bytes_out,
            "convertis": st.converted, "conserves_tels_quels": st.kept_original,
            "octets_economises": st.saved_bytes,
            "originaux_conserves": if cfg.keep_originals { st.converted } else { 0 },
            "dossiers_supprimes": st.dirs_removed,
        },
        "audio": audio_json(st, cfg),
        "destinations": dests,
        "par_type": by_ext,
        "non_classes_par_type": unmatched,
        "meilleurs_gains": top,
        "conflits": diags(&st.conflict_details),
        "erreurs": diags(&st.error_details),
        "avertissements": diags(&st.warning_details),
        "renommes": diags_renamed(&st.renamed_details),
        "remplaces": st.replaced_details.iter().map(|d| json!({
            "source": d.source, "cible": d.target,
            "sauvegarde": (!d.cause.is_empty()).then_some(&d.cause),
        })).collect::<Vec<Value>>(),
    })
}

/// Écrit le rapport sans jamais écraser un fichier existant.
pub fn write(path: &Path, value: &Value) -> io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    let res = f
        .write_all(serde_json::to_string_pretty(value)?.as_bytes())
        .and_then(|_| f.write_all(b"\n"));
    if res.is_err() {
        let _ = fs::remove_file(path);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_clobber_and_valid_json() {
        let p = std::env::temp_dir().join(format!("sortfiles-report-{}.json", std::process::id()));
        let _ = fs::remove_file(&p);
        let v = json!({"a": 1});
        write(&p, &v).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&fs::read_to_string(&p).unwrap()).unwrap(),
            v
        );
        assert!(write(&p, &v).is_err());
        let _ = fs::remove_file(&p);
    }
}
